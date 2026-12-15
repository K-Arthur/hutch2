use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use crate::settings_providers_store as store;
use crate::{keychain, provider_setup, setup};

pub fn list(app_data: &Path) -> Result<Value, String> {
    let marker = setup::load_marker(app_data);
    let selected = setup::selected_engine(app_data);
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(items) = provider_setup::options().as_array() {
        for option in items {
            let id = option.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let record = store::load_record(app_data, id)?;
            entries.push(store::entry_json(
                option,
                record.as_ref(),
                &selected,
                &marker,
            ));
            seen.insert(id.to_string());
        }
    }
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
        entries.push(store::entry_json(
            &option,
            Some(&record),
            &selected,
            &marker,
        ));
    }
    Ok(Value::Array(entries))
}

pub fn save_key(
    app_data: &Path,
    provider_id: &str,
    secret: &str,
    model: &str,
) -> Result<Value, String> {
    validate_id(provider_id)?;
    let profile = provider_setup::hosted(provider_id)?;
    let kind = profile.get("kind").and_then(Value::as_str).unwrap_or("");
    if matches!(kind, "ollama" | "lmstudio" | "local") {
        return Err(format!(
            "{provider_id} is a local provider; it has no key to store. Configure it in Setup."
        ));
    }
    let model = chosen_model(&profile, model);
    if model.is_empty() {
        return Err("Choose a model for this provider.".to_string());
    }
    let reference = keychain::reference(provider_id);
    keychain::store(&reference, secret)?;
    match prepare_connection(app_data, &profile, &reference, &model, secret) {
        Ok(test) => record_success(app_data, provider_id, &model, &reference, test),
        Err(error) => {
            invalidate_marker(app_data, provider_id, &model);
            Err(provider_setup::redact(&error, secret))
        }
    }
}

pub fn remove_key(app_data: &Path, provider_id: &str) -> Result<Value, String> {
    validate_id(provider_id)?;
    let record = store::load_record(app_data, provider_id)?;
    let mut refs = BTreeSet::new();
    refs.insert(keychain::reference(provider_id));
    store::collect_record_refs(record.as_ref(), &mut refs);
    let mut removed = Vec::new();
    for reference in refs {
        if keychain::remove(&reference)? {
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
        "providers": list(app_data)?,
    }))
}

pub fn test_key(app_data: &Path, provider_id: &str) -> Result<Value, String> {
    validate_id(provider_id)?;
    let record = store::load_record(app_data, provider_id)?
        .ok_or_else(|| format!("Provider {provider_id} is not configured yet."))?;
    let (reference, method) = credential_ref(&record);
    if method != "none" {
        if !reference.starts_with("keychain:") {
            return Err(format!(
                "Provider {provider_id} does not reference an OS keychain key."
            ));
        }
        if !keychain::exists(&reference) {
            return Err(format!(
                "No key is stored for {provider_id} at {reference}."
            ));
        }
    }
    let model = store::first_model(&record)
        .ok_or_else(|| format!("Provider {provider_id} has no configured model."))?;
    let router_path = setup::router_path(app_data);
    let previous = store::read_optional_text(&router_path)?;
    provider_setup::write_router(app_data, &record)?;
    let outcome = provider_setup::test_call(app_data, provider_id, &model, "");
    let restored = store::restore_text(&router_path, previous.as_deref());
    finish_test(outcome, restored, provider_id, &model, &reference, method)
}

fn finish_test(
    outcome: Result<Value, String>,
    restored: Result<(), String>,
    provider_id: &str,
    model: &str,
    reference: &str,
    method: &str,
) -> Result<Value, String> {
    match (outcome, restored) {
        (Ok(test), Ok(())) => Ok(json!({
            "provider": provider_id,
            "model": model,
            "key_ref": if method == "none" { Value::Null } else { json!(reference) },
            "test_run": test,
            "router_restored": true,
        })),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Err(error), Err(restore)) => Err(format!(
            "{error}; the router could not be restored: {restore}"
        )),
    }
}

fn prepare_connection(
    app_data: &Path,
    profile: &Value,
    reference: &str,
    model: &str,
    secret: &str,
) -> Result<Value, String> {
    let provider_id = profile.get("id").and_then(Value::as_str).unwrap_or("");
    let record = provider_setup::fetch_provider(app_data, profile, reference, model)?;
    provider_setup::write_router(app_data, &record)?;
    provider_setup::ensure_policy(app_data)?;
    provider_setup::test_call(app_data, provider_id, model, secret)
}

fn record_success(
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
        "providers": list(app_data)?,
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

fn chosen_model(profile: &Value, model: &str) -> String {
    if !model.trim().is_empty() {
        return model.trim().to_string();
    }
    profile
        .get("default_model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn credential_ref(record: &Value) -> (String, &str) {
    let reference = record
        .pointer("/provider/auth/credential_ref")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let method = record
        .pointer("/provider/auth/method")
        .and_then(Value::as_str)
        .unwrap_or("api_key");
    (reference, method)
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
