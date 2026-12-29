//! Creator Studio connection bridge: pre-flight, media staging, Studio
//! settings and platform sign-in. Every call goes through the daemon loopback
//! channel. Client secrets and staging keys travel UI → daemon once and are
//! never returned; sign-in pages open in the user's own browser.

use std::time::Duration;

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;
use crate::commands_run::client_wait;

const READ_TIMEOUT: Duration = Duration::from_secs(4);
const WRITE_TIMEOUT: Duration = Duration::from_secs(8);
const NETWORK_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) fn encode_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(crate) fn call(
    state: &AppState,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<Value, String> {
    let client = client_wait(state, Duration::from_secs(2))
        .map_err(|error| format!("channel_unavailable: {error}"))?;
    client
        .request_problem(method, path, body, timeout)
        .map_err(|problem| {
            let code = if problem.code.is_empty() {
                "http_error"
            } else {
                problem.code.as_str()
            };
            format!("{}: {}", code, problem.message)
        })
}

#[tauri::command(async)]
pub fn studio_preflight(
    plan_id: String,
    item_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/plans/{}/items/{}/preflight",
        encode_segment(&plan_id),
        encode_segment(&item_id)
    );
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_staging_get(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/studio/staging", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_staging_put(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "PUT",
        "/v1/studio/staging",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn studio_staging_delete(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "DELETE", "/v1/studio/staging", None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_staging_test(state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/studio/staging/test",
        None,
        NETWORK_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn studio_settings_get(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/studio/settings", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_settings_put(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "PUT",
        "/v1/studio/settings",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn studio_oauth_apps(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/studio/oauth/apps", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_oauth_app_put(
    platform: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/studio/oauth/apps/{}", encode_segment(&platform));
    call(&state, "PUT", &path, Some(&payload), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_oauth_app_delete(
    platform: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/studio/oauth/apps/{}", encode_segment(&platform));
    call(&state, "DELETE", &path, None, WRITE_TIMEOUT)
}

/// Start a loopback sign-in and open the provider's consent page. The reply
/// says whether the browser opened so the UI can offer the link instead.
#[tauri::command(async)]
pub fn studio_oauth_start(
    platform: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/studio/oauth/{}/start", encode_segment(&platform));
    let mut attempt = call(&state, "POST", &path, Some(&payload), WRITE_TIMEOUT)?;
    let url = attempt
        .get("authorize_url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let opened = crate::platform::open_url(&url);
    if let Value::Object(fields) = &mut attempt {
        fields.insert("browser_opened".to_string(), json!(opened.is_ok()));
        if let Err(message) = opened {
            fields.insert("browser_error".to_string(), json!(message));
        }
    }
    Ok(attempt)
}

#[tauri::command(async)]
pub fn studio_oauth_status(
    attempt_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/studio/oauth/attempts/{}", encode_segment(&attempt_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_oauth_cancel(
    attempt_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/oauth/attempts/{}/cancel",
        encode_segment(&attempt_id)
    );
    call(&state, "POST", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_account_disconnect(
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/accounts/{}/disconnect",
        encode_segment(&account_id)
    );
    call(&state, "POST", &path, None, NETWORK_TIMEOUT)
}
