//! Generative video (Creator Mode Upgrade C) Tauri IPC bridge.
//! All calls forward to the daemon loopback `/v1/studio/videogen/*` endpoints;
//! API keys are never returned to the webview.

use std::time::Duration;

use serde_json::Value;
use tauri::State;

use crate::AppState;
use crate::commands_run::client_wait;

const READ_TIMEOUT: Duration = Duration::from_secs(4);
const WRITE_TIMEOUT: Duration = Duration::from_secs(12);
const GEN_TIMEOUT: Duration = Duration::from_secs(60);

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
            format!("{code}: {}", problem.message)
        })
}

#[tauri::command(async)]
pub fn videogen_adapters(state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "GET",
        "/v1/studio/videogen/adapters",
        None,
        READ_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn videogen_configure_provider(
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/studio/videogen/providers",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn videogen_estimate(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/studio/videogen/estimate",
        Some(&payload),
        READ_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn videogen_jobs_list(state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "GET",
        "/v1/studio/videogen/jobs",
        None,
        READ_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn videogen_draft_submit(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/studio/videogen/jobs",
        Some(&payload),
        GEN_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn videogen_job_promote(
    job_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/videogen/jobs/{}/promote",
        encode_segment(&job_id)
    );
    call(&state, "POST", &path, Some(&payload), GEN_TIMEOUT)
}

#[tauri::command(async)]
pub fn videogen_job_cancel(job_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/videogen/jobs/{}/cancel",
        encode_segment(&job_id)
    );
    call(
        &state,
        "POST",
        &path,
        Some(&serde_json::json!({})),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn videogen_job_insert(
    job_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/studio/videogen/jobs/{}/insert",
        encode_segment(&job_id)
    );
    call(&state, "POST", &path, Some(&payload), WRITE_TIMEOUT)
}
