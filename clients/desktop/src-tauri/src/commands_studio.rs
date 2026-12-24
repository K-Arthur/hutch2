//! Creator Studio bridge for the desktop shell. Every call goes through the
//! daemon loopback channel; token material is never sent back to the UI.

use std::time::Duration;

use serde_json::Value;
use tauri::State;

use crate::AppState;
use crate::commands_run::client_wait;

const READ_TIMEOUT: Duration = Duration::from_secs(4);
const WRITE_TIMEOUT: Duration = Duration::from_secs(8);
const ITEM_ACTIONS: [&str; 8] = [
    "validate",
    "draft",
    "submit",
    "schedule",
    "approve",
    "reschedule",
    "publish",
    "export",
];

fn encode_segment(value: &str) -> String {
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

fn call(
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

/// Full Creator Studio overview: plans, items, accounts and workflow presets.
#[tauri::command(async)]
pub fn studio_view(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/studio/overview", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_plan_create(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/studio/plans",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn studio_item_add(
    plan_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/studio/plans/{}/items", encode_segment(&plan_id));
    call(&state, "POST", &path, Some(&payload), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_item_action(
    plan_id: String,
    item_id: String,
    action: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    if !ITEM_ACTIONS.contains(&action.as_str()) {
        return Err(format!("invalid_action: unknown item action {action}"));
    }
    let path = format!(
        "/v1/studio/plans/{}/items/{}/{}",
        encode_segment(&plan_id),
        encode_segment(&item_id),
        encode_segment(&action)
    );
    let body =
        if action == "validate" || action == "draft" || action == "submit" || action == "export" {
            None
        } else {
            Some(&payload)
        };
    call(&state, "POST", &path, body, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_workflow_run(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/studio/workflows/run",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn studio_account_connect(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/studio/accounts",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn studio_account_remove(
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/studio/accounts/{}", encode_segment(&account_id));
    call(&state, "DELETE", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_status(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/studio/status", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_accounts_list(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/studio/accounts", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_account_refresh(
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/accounts/{}/refresh",
        encode_segment(&account_id)
    );
    call(&state, "POST", &path, None, WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_plan_update(
    plan_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/studio/plans/{}", encode_segment(&plan_id));
    call(&state, "PATCH", &path, Some(&payload), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_item_update(
    plan_id: String,
    item_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/plans/{}/items/{}",
        encode_segment(&plan_id),
        encode_segment(&item_id)
    );
    call(&state, "PATCH", &path, Some(&payload), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn studio_item_delete(
    plan_id: String,
    item_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/plans/{}/items/{}",
        encode_segment(&plan_id),
        encode_segment(&item_id)
    );
    call(&state, "DELETE", &path, None, WRITE_TIMEOUT)
}
