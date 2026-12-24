use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::keychain;
use crate::setup;

pub(crate) fn entry_json(
    option: &Value,
    record: Option<&Value>,
    selected: &Option<Value>,
    marker: &Value,
) -> Value {
    let id = text(option, "id");
    let kind = text(option, "kind");
    let (key_required, key_ref, key_present) = key_fields(record, &kind, &id);
    let (is_selected, selected_model) = selected_fields(selected, &id);
    let tested = marker.get("provider").and_then(Value::as_str) == Some(id.as_str())
        && marker
            .get("test_run_id")
            .is_some_and(|value| !value.is_null());
    let test_run_id = tested.then(|| marker.get("test_run_id").cloned().unwrap_or(Value::Null));
    let status = provider_status(record.is_some(), key_required, key_present, tested);
    let model = chosen_model(option, record, selected_model);
    let models = model_ids(record);
    let model_details = model_details(record);
    let bot_keys = bot_keys_json(record);
    json!({
        "id": id,
        "name": text(option, "name"),
        "kind": kind,
        "api_base": text(option, "api_base"),
        "note": text(option, "note"),
        "default_model": option.get("default_model").cloned().unwrap_or(Value::Null),
        "model": model,
        "models": models,
        "model_details": model_details,
        "configured": record.is_some(),
        "key_required": key_required,
        "key_ref": key_ref,
        "key_present": key_present,
        "bot_keys": bot_keys,
        "selected": is_selected,
        "tested": tested,
        "test_run_id": test_run_id,
        "status": status,
    })
}

fn key_fields(record: Option<&Value>, kind: &str, id: &str) -> (bool, Option<String>, bool) {
    let record_method = record
        .and_then(|value| value.pointer("/provider/auth/method"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let key_required = if record_method.is_empty() {
        !matches!(kind, "ollama" | "lmstudio" | "local")
    } else {
        record_method != "none"
    };
    if !key_required {
        return (false, None, false);
    }
    let key_ref = record
        .and_then(|value| value.pointer("/provider/auth/credential_ref"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| Some(keychain::reference(id)));
    let present = key_ref.as_deref().map(reference_present).unwrap_or(false);
    (true, key_ref, present)
}

fn selected_fields(selected: &Option<Value>, id: &str) -> (bool, Option<String>) {
    let is_selected = selected
        .as_ref()
        .and_then(|value| value.get("provider"))
        .and_then(Value::as_str)
        == Some(id);
    let model = if is_selected {
        selected
            .as_ref()
            .and_then(|value| value.get("model"))
            .and_then(Value::as_str)
            .map(str::to_string)
    } else {
        None
    };
    (is_selected, model)
}

fn chosen_model(option: &Value, record: Option<&Value>, selected: Option<String>) -> String {
    selected
        .or_else(|| record.and_then(first_model))
        .or_else(|| {
            option
                .get("default_model")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
}

fn model_ids(record: Option<&Value>) -> Vec<String> {
    record
        .and_then(|value| value.get("models"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn model_details(record: Option<&Value>) -> Vec<Value> {
    record
        .and_then(|value| value.get("models"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("id").and_then(Value::as_str)?;
                    let modes = item
                        .get("execution_modes")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_else(|| vec![json!("standard")]);
                    let persistent = modes.iter().any(|mode| mode.as_str() == Some("persistent"))
                        && responses_capable(item.get("responses_api"));
                    Some(json!({
                        "id": id,
                        "execution_modes": modes,
                        "responses_api": item.get("responses_api").cloned().unwrap_or(Value::Null),
                        "persistent": persistent,
                        "supports_persistent": persistent,
                    }))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn responses_capable(api: Option<&Value>) -> bool {
    let Some(api) = api.filter(|value| value.is_object()) else {
        return false;
    };
    let flag = |key: &str| api.get(key).and_then(Value::as_bool) == Some(true);
    let chained = api.get("state_chaining").and_then(Value::as_str) == Some("previous_response_id")
        && flag("store_allowed");
    let looped = flag("continuation_loop")
        || api.get("state_chaining").and_then(Value::as_str) == Some("continuation_loop");
    flag("supported")
        && flag("streaming")
        && flag("tools")
        && (chained || looped)
        && api
            .get("verified_at")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty())
}

fn provider_status(
    configured: bool,
    key_required: bool,
    key_present: bool,
    tested: bool,
) -> &'static str {
    if !configured && !key_present {
        "no_key"
    } else if key_required && !key_present {
        "key_missing"
    } else if !configured {
        "key_stored"
    } else if tested {
        "connected"
    } else {
        "configured_untested"
    }
}

fn bot_keys_json(record: Option<&Value>) -> Vec<Value> {
    record
        .and_then(|value| value.get("bot_keys"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    let key_ref = item.get("key_ref").and_then(Value::as_str).unwrap_or("");
                    json!({
                        "bot_id": item.get("bot_id").cloned().unwrap_or(Value::Null),
                        "key_ref": key_ref,
                        "key_present": reference_present(key_ref),
                        "provider_spend_limit_usd": item.get("provider_spend_limit_usd").cloned().unwrap_or(Value::Null),
                        "limit_enforced_by": item.get("limit_enforced_by").cloned().unwrap_or(Value::Null),
                        "hutch_cap_usd": item.get("hutch_cap_usd").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn reference_present(reference: &str) -> bool {
    if reference.starts_with("keychain:") {
        return keychain::exists(reference);
    }
    if let Some(name) = reference.strip_prefix("env:") {
        return std::env::var(name).is_ok_and(|value| !value.is_empty());
    }
    false
}

pub(crate) fn collect_record_refs(record: Option<&Value>, refs: &mut BTreeSet<String>) {
    let Some(record) = record else {
        return;
    };
    if let Some(reference) = record
        .pointer("/provider/auth/credential_ref")
        .and_then(Value::as_str)
        .filter(|value| value.starts_with("keychain:"))
    {
        refs.insert(reference.to_string());
    }
    if let Some(items) = record.get("bot_keys").and_then(Value::as_array) {
        for item in items {
            if let Some(reference) = item
                .get("key_ref")
                .and_then(Value::as_str)
                .filter(|value| value.starts_with("keychain:"))
            {
                refs.insert(reference.to_string());
            }
        }
    }
}

pub(crate) fn configured_records(app_data: &Path) -> Result<Vec<Value>, String> {
    let directory = setup::providers_dir(app_data);
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .collect();
    paths.sort();
    let mut records = Vec::new();
    for path in paths {
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
        records.push(value);
    }
    Ok(records)
}

pub(crate) fn load_record(app_data: &Path, provider_id: &str) -> Result<Option<Value>, String> {
    load_optional_json(&setup::providers_dir(app_data).join(format!("{provider_id}.json")))
}

fn load_optional_json(path: &Path) -> Result<Option<Value>, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| format!("invalid JSON in {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

pub(crate) fn remove_file_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove {}: {error}", path.display())),
    }
}

pub(crate) fn first_model(record: &Value) -> Option<String> {
    record
        .get("models")
        .and_then(Value::as_array)
        .and_then(|models| models.first())
        .and_then(|model| model.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, persistent: bool) -> Value {
        let responses = if persistent {
            json!({
                "protocol": "responses",
                "supported": true,
                "state_chaining": "previous_response_id",
                "continuation_loop": true,
                "store_allowed": true,
                "streaming": true,
                "tools": true,
                "verified_at": "2026-12-23T00:00:00Z"
            })
        } else {
            Value::Null
        };
        json!({
            "id": id,
            "execution_modes": if persistent { json!(["standard", "persistent"]) } else { json!(["standard"]) },
            "responses_api": responses
        })
    }

    #[test]
    fn model_details_expose_persistent_only_for_verified_capable_models() {
        let record = json!({"models": [model("gpt-5.1", true), model("gpt-4.1", false)]});
        let details = model_details(Some(&record));
        assert_eq!(details[0]["persistent"], true);
        assert_eq!(details[0]["supports_persistent"], true);
        assert_eq!(details[1]["persistent"], false);
        assert_eq!(details[1]["supports_persistent"], false);
    }
}
