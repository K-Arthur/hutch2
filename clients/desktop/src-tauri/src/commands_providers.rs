//! Provider experience IPC bridge: provider directory, media/search provider
//! selection, accounts, local endpoints, connection checks and runtime
//! selection. Every operation goes through the live daemon; nothing is cached
//! or invented in the desktop shell.

use std::time::Duration;

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;
use crate::commands_connect::encode_segment;
use crate::commands_media::{READ_TIMEOUT, WRITE_TIMEOUT, call};

const CHECK_TIMEOUT: Duration = Duration::from_secs(45);

fn query_value(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
}

fn with_query(base: &str, pairs: &[(&str, Option<String>)]) -> String {
    let mut out = base.to_string();
    let mut first = !base.contains('?');
    for (key, value) in pairs {
        let Some(value) = value else { continue };
        out.push(if first { '?' } else { '&' });
        first = false;
        out.push_str(key);
        out.push('=');
        out.push_str(&encode_segment(value));
    }
    out
}

fn attempt(path: &str, state: &AppState, errors: &mut Vec<(String, String)>, key: &str) -> Value {
    match call(state, "GET", path, None, READ_TIMEOUT) {
        Ok(value) => value,
        Err(error) => {
            errors.push((key.to_string(), error));
            Value::Null
        }
    }
}

#[tauri::command(async)]
pub fn providers_overview(
    category: Option<String>,
    capability: Option<String>,
    group: Option<String>,
    search: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let model_path = with_query(
        "/v1/providers",
        &[
            ("category", query_value(&category)),
            ("capability", query_value(&capability)),
            ("group", query_value(&group)),
        ],
    );
    let media_path = with_query(
        "/v1/media/providers",
        &[
            ("category", query_value(&category)),
            ("capability", query_value(&capability)),
            ("search", query_value(&search)),
        ],
    );
    let mut errors: Vec<(String, String)> = Vec::new();
    let model_providers = attempt(&model_path, &state, &mut errors, "model_providers");
    let runtimes = attempt("/v1/runtimes", &state, &mut errors, "runtimes");
    let media_providers = attempt(&media_path, &state, &mut errors, "media_providers");
    let websearch = attempt("/v1/websearch", &state, &mut errors, "websearch");
    let generation_jobs = attempt(
        "/v1/media/generation/jobs",
        &state,
        &mut errors,
        "generation_jobs",
    );
    let error_map: serde_json::Map<String, Value> = errors
        .into_iter()
        .map(|(key, error)| (key, Value::String(error)))
        .collect();
    Ok(json!({
        "model_providers": model_providers,
        "runtimes": runtimes,
        "media_providers": media_providers,
        "websearch": websearch,
        "generation_jobs": generation_jobs,
        "errors": error_map,
    }))
}

#[tauri::command(async)]
pub fn provider_detail(
    kind: String,
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let id = encode_segment(&provider_id);
    match kind.as_str() {
        "model" => call(
            &state,
            "GET",
            &format!("/v1/providers/{id}"),
            None,
            READ_TIMEOUT,
        ),
        "media" => call(
            &state,
            "GET",
            &format!("/v1/media/providers/{id}"),
            None,
            READ_TIMEOUT,
        ),
        "search" => call(&state, "GET", "/v1/websearch", None, READ_TIMEOUT),
        other => Err(format!("unknown provider kind {other}")),
    }
}

#[tauri::command(async)]
pub fn provider_media_key_store(
    provider_id: String,
    key: String,
    account_id: Option<String>,
    label: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/media/providers/{}/key", encode_segment(&provider_id));
    let mut body = json!({ "key": key });
    if let Some(account_id) = account_id.filter(|value| !value.trim().is_empty()) {
        body["account_id"] = json!(account_id);
    }
    if let Some(label) = label.filter(|value| !value.trim().is_empty()) {
        body["label"] = json!(label);
    }
    call(&state, "POST", &path, Some(&body), CHECK_TIMEOUT)
}

#[tauri::command(async)]
pub fn provider_media_check(
    provider_id: String,
    account_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/media/providers/{}/check", encode_segment(&provider_id));
    let mut body = serde_json::Map::new();
    if let Some(account_id) = account_id.filter(|value| !value.trim().is_empty()) {
        body.insert("account_id".to_string(), Value::String(account_id));
    }
    call(
        &state,
        "POST",
        &path,
        Some(&Value::Object(body)),
        CHECK_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn provider_media_endpoint(
    provider_id: String,
    base_url: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/media/providers/{}/endpoint",
        encode_segment(&provider_id)
    );
    call(
        &state,
        "PUT",
        &path,
        Some(&json!({ "base_url": base_url })),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn provider_media_account_select(
    provider_id: String,
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/media/providers/{}/accounts/select",
        encode_segment(&provider_id)
    );
    call(
        &state,
        "POST",
        &path,
        Some(&json!({ "account_id": account_id })),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn provider_media_account_remove(
    provider_id: String,
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/media/providers/{}/accounts/{}",
        encode_segment(&provider_id),
        encode_segment(&account_id)
    );
    call(&state, "DELETE", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn provider_media_selection(
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/selection",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn provider_search_config(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "PUT",
        "/v1/websearch/config",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn provider_search_key(
    provider_id: String,
    key: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/websearch/providers/{}/key",
        encode_segment(&provider_id)
    );
    call(
        &state,
        "POST",
        &path,
        Some(&json!({ "key": key })),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn provider_search_key_remove(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/websearch/providers/{}/key",
        encode_segment(&provider_id)
    );
    call(&state, "DELETE", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn provider_runtime_select(
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/runtimes/selection",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}
