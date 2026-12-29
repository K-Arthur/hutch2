//! `/v1/vault/*` bridge for the desktop shell. Secret values are write-only:
//! this module never returns a stored value to the webview, and it only sends
//! a value on create or replace. All calls go through the daemon channel.

use std::time::Duration;

use serde_json::{Map, Value, json};
use tauri::{AppHandle, State};

use crate::AppState;
use crate::commands_run::client_wait;

const TIMEOUT: Duration = Duration::from_secs(15);

fn client(app: &AppHandle, state: &AppState) -> Result<crate::channel::DaemonClient, String> {
    crate::service::ensure_service(app, &state.app_data)?;
    client_wait(state, Duration::from_secs(5))
}

fn safe_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 80
        || !id.chars().all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.')
        })
    {
        return Err("invalid_request: the record id is malformed".to_string());
    }
    Ok(())
}

fn payload_object(payload: &Value) -> Result<Map<String, Value>, String> {
    payload
        .as_object()
        .cloned()
        .ok_or_else(|| "invalid_request: the vault payload must be an object".to_string())
}

fn get_or_record(
    client: &crate::channel::DaemonClient,
    path: &str,
    key: &str,
    errors: &mut Map<String, Value>,
) -> Value {
    match client.get(path, TIMEOUT) {
        Ok(value) => value.get(key).cloned().unwrap_or_else(|| json!([])),
        Err(error) => {
            errors.insert(path.to_string(), json!(error));
            json!([])
        }
    }
}

#[tauri::command(async)]
pub fn vault_view(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let client = match client(&app, &state) {
        Ok(client) => client,
        Err(reason) => return Ok(json!({"available": false, "reason": reason})),
    };
    let status = match client.get("/v1/vault/status", TIMEOUT) {
        Ok(status) => status,
        Err(reason) => return Ok(json!({"available": false, "reason": reason})),
    };
    let mut errors = Map::new();
    let records = get_or_record(&client, "/v1/vault/records", "records", &mut errors);
    let audit = get_or_record(&client, "/v1/vault/audit", "entries", &mut errors);
    let capabilities = get_or_record(
        &client,
        "/v1/vault/capabilities",
        "capabilities",
        &mut errors,
    );
    Ok(json!({
        "available": true,
        "status": status,
        "records": records,
        "audit": audit,
        "capabilities": capabilities,
        "errors": errors,
    }))
}

#[tauri::command(async)]
pub fn vault_create(
    payload: Value,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let payload = payload_object(&payload)?;
    let client = client(&app, &state)?;
    client.post("/v1/vault/records", Some(&Value::Object(payload)), TIMEOUT)
}

#[tauri::command(async)]
pub fn vault_update(
    id: String,
    payload: Value,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    safe_id(&id)?;
    let payload = payload_object(&payload)?;
    let client = client(&app, &state)?;
    client.request(
        "PATCH",
        &format!("/v1/vault/records/{id}"),
        Some(&Value::Object(payload)),
        TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn vault_revoke(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    safe_id(&id)?;
    let client = client(&app, &state)?;
    client.post(
        &format!("/v1/vault/records/{id}/revoke"),
        Some(&json!({})),
        TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn vault_delete(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    safe_id(&id)?;
    let client = client(&app, &state)?;
    client.request("DELETE", &format!("/v1/vault/records/{id}"), None, TIMEOUT)
}

#[tauri::command(async)]
pub fn vault_verify(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client(&app, &state)?;
    client.post("/v1/vault/verify", Some(&json!({})), TIMEOUT)
}

#[tauri::command(async)]
pub fn vault_rotate(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client(&app, &state)?;
    client.post("/v1/vault/rotate", Some(&json!({})), TIMEOUT)
}

#[tauri::command(async)]
pub fn vault_capability_revoke(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    if !id.starts_with("cap-")
        || id.len() > 80
        || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return Err("invalid_request: the capability id is malformed".to_string());
    }
    let client = client(&app, &state)?;
    client.request(
        "DELETE",
        &format!("/v1/vault/capabilities/{id}"),
        None,
        TIMEOUT,
    )
}
