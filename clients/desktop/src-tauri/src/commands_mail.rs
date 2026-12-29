//! Email bridge for the desktop shell: accounts, OAuth/IMAP setup, reading,
//! drafts, approval-gated send requests and mailbox actions. Every call goes
//! through the daemon loopback channel; credentials never pass through here.

use std::time::Duration;

use serde_json::Value;
use tauri::State;

use crate::AppState;
use crate::commands_connect::{call, encode_segment};

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const NETWORK_TIMEOUT: Duration = Duration::from_secs(30);

#[tauri::command(async)]
pub fn mail_providers(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/mail/providers", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_accounts(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/mail/accounts", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_account_create(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/mail/accounts",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn mail_account_status(
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/mail/accounts/{}/status", encode_segment(&account_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_account_test(account_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/mail/accounts/{}/test", encode_segment(&account_id));
    call(&state, "POST", &path, None, NETWORK_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_account_default(
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/mail/accounts/{}/default", encode_segment(&account_id));
    call(&state, "POST", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_account_disconnect(
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/mail/accounts/{}", encode_segment(&account_id));
    call(&state, "DELETE", &path, None, NETWORK_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_oauth_app_put(
    provider: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/mail/providers/{}/app", encode_segment(&provider));
    call(&state, "PUT", &path, Some(&payload), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_oauth_app_delete(
    provider: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/mail/providers/{}/app", encode_segment(&provider));
    call(&state, "DELETE", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_oauth_start(
    account_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/mail/accounts/{}/oauth/start",
        encode_segment(&account_id)
    );
    let mut attempt = call(&state, "POST", &path, Some(&payload), WRITE_TIMEOUT)?;
    let url = attempt
        .get("authorize_url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let opened = crate::platform::open_url(&url);
    if let Value::Object(fields) = &mut attempt {
        fields.insert(
            "browser_opened".to_string(),
            serde_json::json!(opened.is_ok()),
        );
        if let Err(message) = opened {
            fields.insert("browser_error".to_string(), serde_json::json!(message));
        }
    }
    Ok(attempt)
}

#[tauri::command(async)]
pub fn mail_oauth_status(attempt_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/mail/oauth/{}", encode_segment(&attempt_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_oauth_cancel(attempt_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/mail/oauth/{}/cancel", encode_segment(&attempt_id));
    call(&state, "POST", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_imap_test(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/mail/accounts/imap/test",
        Some(&payload),
        NETWORK_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn mail_imap_save(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/mail/accounts/imap",
        Some(&payload),
        NETWORK_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn mail_folders(account_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/mail/accounts/{}/folders", encode_segment(&account_id));
    call(&state, "GET", &path, None, NETWORK_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_send_as(account_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/mail/accounts/{}/send-as", encode_segment(&account_id));
    call(&state, "GET", &path, None, NETWORK_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_search(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/mail/search",
        Some(&payload),
        NETWORK_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn mail_thread(
    account_id: String,
    thread_id: String,
    folder: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut path = format!(
        "/v1/mail/threads/{}?account_id={}",
        encode_segment(&thread_id),
        encode_segment(&account_id)
    );
    if let Some(folder) = folder.filter(|value| !value.is_empty()) {
        path.push_str(&format!("&folder={}", encode_segment(&folder)));
    }
    call(&state, "GET", &path, None, NETWORK_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_drafts(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/mail/drafts", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_draft_create(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/mail/drafts",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn mail_draft_get(draft_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/mail/drafts/{}", encode_segment(&draft_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_draft_update(
    draft_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/mail/drafts/{}", encode_segment(&draft_id));
    call(&state, "PATCH", &path, Some(&payload), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_draft_request_send(
    draft_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/mail/drafts/{}/request-send", encode_segment(&draft_id));
    call(&state, "POST", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn mail_action(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/mail/actions",
        Some(&payload),
        NETWORK_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn mail_action_undo(action_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/mail/actions/{}/undo", encode_segment(&action_id));
    call(&state, "POST", &path, None, NETWORK_TIMEOUT)
}
