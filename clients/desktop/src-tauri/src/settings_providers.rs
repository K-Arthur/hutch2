use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::settings_providers_store as store;
use crate::{keychain, provider_catalog, provider_setup, setup};

/// List provider options from the live catalog plus any configured local
/// records. When the daemon is unreachable the local records are still real
/// state, and the connection error is returned beside them so the UI can show
/// it instead of inventing a catalog.
pub fn list(client: Option<&DaemonClient>, app_data: &Path) -> (Value, Option<String>) {
    let marker = setup::load_marker(app_data);
    let selected = setup::selected_engine(app_data);
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    let mut errors = Vec::new();
    let catalog = match client {
        Some(client) => provider_catalog::options(client),
        None => {
            Err("The Hutch daemon service is not connected. Choose Retry to start it.".to_string())
        }
    };
    let catalog = match catalog {
        Ok(value) => Some(value),
        Err(error) => {
            errors.push(error);
            None
        }
    };
    if let Some(Value::Array(items)) = catalog {
        for option in &items {
            let id = option.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            match store::load_record(app_data, id) {
                Ok(record) => {
                    entries.push(store::entry_json(
                        option,
                        record.as_ref(),
                        &selected,
                        &marker,
                    ));
                    seen.insert(id.to_string());
                }
                Err(error) => errors.push(error),
            }
        }
    }
    if let Err(error) = append_configured(app_data, &selected, &marker, &mut seen, &mut entries) {
        errors.push(error);
    }
    let error = (!errors.is_empty()).then(|| errors.join(" "));
    (Value::Array(entries), error)
}

fn append_configured(
    app_data: &Path,
    selected: &Option<Value>,
    marker: &Value,
    seen: &mut BTreeSet<String>,
    entries: &mut Vec<Value>,
) -> Result<(), String> {
    for record in store::configured_records(app_data)? {
        let id = record
            .pointer("/provider/id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let option = json!({
            "id": id,
            "name": record.pointer("/provider/display_name").and_then(Value::as_str).unwrap_or(&id),
            "kind": record.pointer("/provider/kind").and_then(Value::as_str).unwrap_or("other"),
            "api_base": record.pointer("/provider/api_base").and_then(Value::as_str).unwrap_or(""),
            "default_model": store::first_model(&record).unwrap_or_default(),
            "note": "Configured provider.",
        });
        entries.push(store::entry_json(&option, Some(&record), selected, marker));
    }
    Ok(())
}

pub fn save_key(
    client: &DaemonClient,
    app_data: &Path,
    provider_id: &str,
    secret: &str,
    model: &str,
) -> Result<Value, String> {
    validate_id(provider_id)?;
    let profile = provider_catalog::hosted(client, provider_id)?;
    let kind = profile.get("kind").and_then(Value::as_str).unwrap_or("");
    if matches!(kind, "ollama" | "lmstudio" | "local") {
        return Err(format!(
            "{provider_id} is a local provider; it has no key to store. Configure it in Setup."
        ));
    }
    match provider_setup::connect_own_key(client, app_data, provider_id, secret, model) {
        Ok(outcome) => {
            let model = outcome
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or(model.trim())
                .to_string();
            let reference = outcome
                .get("key_ref")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| keychain::reference(provider_id));
            let test = outcome.get("test_run").cloned().unwrap_or(Value::Null);
            record_success(client, app_data, provider_id, &model, &reference, test)
        }
        Err(error) => {
            invalidate_marker(app_data, provider_id, model.trim());
            Err(error)
        }
    }
}

pub fn remove_key(
    client: &DaemonClient,
    app_data: &Path,
    provider_id: &str,
) -> Result<Value, String> {
    validate_id(provider_id)?;
    let record = store::load_record(app_data, provider_id)?;
    let mut refs = BTreeSet::new();
    refs.insert(keychain::reference(provider_id));
    store::collect_record_refs(record.as_ref(), &mut refs);
    let daemon_result = provider_setup::remove_provider(client, provider_id)?;
    let mut removed = Vec::new();
    if let Some(reference) = daemon_result.get("key_ref").and_then(Value::as_str)
        && daemon_result.get("removed").and_then(Value::as_bool) == Some(true)
    {
        removed.push(reference.to_string());
    }
    for reference in refs {
        if keychain::remove(&reference)? && !removed.contains(&reference) {
            removed.push(reference);
        }
    }
    store::remove_file_if_present(
        &setup::providers_dir(app_data).join(format!("{provider_id}.json")),
    )?;
    let selected = setup::selected_engine(app_data).and_then(|engine| {
        engine
            .get("provider")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    if selected.as_deref() == Some(provider_id) {
        store::remove_file_if_present(&setup::router_path(app_data))?;
        invalidate_marker(app_data, provider_id, "");
    }
    Ok(json!({
        "removed_keys": removed,
        "provider": provider_id,
        "providers": list(Some(client), app_data).0,
    }))
}

pub fn test_key(
    client: &DaemonClient,
    app_data: &Path,
    provider_id: &str,
) -> Result<Value, String> {
    validate_id(provider_id)?;
    if store::load_record(app_data, provider_id)?.is_none() {
        return Err(format!("Provider {provider_id} is not configured yet."));
    }
    let outcome = provider_setup::check_provider(client, provider_id, None, true)?;
    let mut view = outcome;
    if let Some(map) = view.as_object_mut() {
        let test = map.remove("test").unwrap_or(Value::Null);
        map.insert("test_run".to_string(), test);
        map.insert("router_restored".to_string(), json!(true));
    }
    Ok(view)
}

fn record_success(
    client: &DaemonClient,
    app_data: &Path,
    provider_id: &str,
    model: &str,
    reference: &str,
    test: Value,
) -> Result<Value, String> {
    let marker = setup::update_marker(
        app_data,
        json!({
            "provider": provider_id,
            "model": model,
            "test_run_id": test.get("run_id").cloned().unwrap_or(Value::Null),
            "connected_at": setup::now_unix(),
            "skipped_at": Value::Null,
        }),
    )?;
    Ok(json!({
        "connected": true,
        "provider": provider_id,
        "model": model,
        "key_ref": reference,
        "test_run": test,
        "marker": marker,
        "providers": list(Some(client), app_data).0,
    }))
}

fn invalidate_marker(app_data: &Path, provider_id: &str, model: &str) {
    let _ = setup::update_marker(
        app_data,
        json!({
            "provider": provider_id,
            "model": model,
            "test_run_id": Value::Null,
            "connected_at": Value::Null,
            "completed_at": Value::Null,
            "skipped_at": Value::Null,
        }),
    );
}

fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || !id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
    {
        return Err(format!("invalid provider id {id}"));
    }
    Ok(())
}
