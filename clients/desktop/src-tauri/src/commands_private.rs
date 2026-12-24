use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State};

use crate::AppState;
use crate::commands_run::{client, client_wait};
use crate::{preferences, settings_providers_store};

const PREVIEW_TIMEOUT: Duration = Duration::from_secs(3);
const RUN_TIMEOUT: Duration = Duration::from_secs(10);
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(5);

fn channel_error(message: String) -> Value {
    json!({
        "ok": false,
        "error": {
            "status": 0,
            "code": "channel_unavailable",
            "message": message,
            "retryable": true,
            "details": Value::Null,
        }
    })
}

fn problem_result(problem: crate::channel::Problem) -> Value {
    json!({ "ok": false, "error": problem.to_json() })
}

fn resolve_client(state: &AppState, wait: bool) -> Result<crate::channel::DaemonClient, Value> {
    let outcome = if wait {
        client_wait(state, Duration::from_secs(2))
    } else {
        client(state)
    };
    outcome.map_err(channel_error)
}

/// Percent-encodes a query value for the daemon's loopback routes.
fn encode_query(value: &str) -> String {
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

/// Reads the daemon's pre-send model preview. The client never answers
/// local-or-cloud itself: every flag and warning comes from this response.
#[tauri::command(async)]
pub fn private_model_preview(
    bot_id: Option<String>,
    provider: Option<String>,
    model: Option<String>,
    state: State<'_, AppState>,
) -> Value {
    let client = match resolve_client(&state, false) {
        Ok(client) => client,
        Err(error) => return error,
    };
    let bot = bot_id.as_deref().unwrap_or("default");
    let mut path = format!("/v1/private/model?bot_id={}", encode_query(bot));
    if let Some(value) = provider.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        path.push_str("&provider=");
        path.push_str(&encode_query(value));
    }
    if let Some(value) = model.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        path.push_str("&model=");
        path.push_str(&encode_query(value));
    }
    match client.request_problem("GET", &path, None, PREVIEW_TIMEOUT) {
        Ok(preview) => json!({ "ok": true, "preview": preview }),
        Err(problem) => problem_result(problem),
    }
}

/// Lists configured providers and their declared models for the private
/// picker. Local-or-cloud and warnings still come only from the preview route.
#[tauri::command(async)]
pub fn private_model_options(state: State<'_, AppState>) -> Value {
    match settings_providers_store::configured_records(&state.app_data) {
        Ok(records) => {
            let providers: Vec<Value> = records.iter().filter_map(provider_entry).collect();
            json!({ "available": true, "providers": providers })
        }
        Err(reason) => json!({ "available": false, "reason": reason, "providers": [] }),
    }
}

fn provider_entry(record: &Value) -> Option<Value> {
    let id = record.pointer("/provider/id").and_then(Value::as_str)?;
    let name = record
        .pointer("/provider/display_name")
        .and_then(Value::as_str)
        .unwrap_or(id);
    let kind = record
        .pointer("/provider/kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    let models: Vec<Value> = record
        .get("models")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|model| {
                    let model_id = model.get("id").and_then(Value::as_str)?;
                    let model_name = model
                        .get("display_name")
                        .and_then(Value::as_str)
                        .unwrap_or(model_id);
                    Some(json!({ "id": model_id, "name": model_name }))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(json!({ "id": id, "name": name, "kind": kind, "models": models }))
}

/// Starts a private run with the exact provider and model the preview named.
/// Empty values are refused here and never fall back to a saved or default run.
#[tauri::command(async)]
pub fn private_create_run(
    assistant_id: String,
    prompt: String,
    provider: String,
    model: String,
    state: State<'_, AppState>,
) -> Value {
    if provider.trim().is_empty() || model.trim().is_empty() {
        return json!({
            "ok": false,
            "error": {
                "status": 400,
                "code": "private_model_required",
                "message": "choose a model for the private run",
                "retryable": false,
                "details": Value::Null,
            }
        });
    }
    let client = match resolve_client(&state, true) {
        Ok(client) => client,
        Err(error) => return error,
    };
    let body = json!({
        "prompt": prompt,
        "bot_id": assistant_id,
        "private": true,
        "provider": provider.trim(),
        "model_override": model.trim(),
    });
    match client.request_problem("POST", "/v1/runs", Some(&body), RUN_TIMEOUT) {
        Ok(run) => {
            state.presence_wake.notify();
            json!({ "ok": true, "run": run })
        }
        Err(problem) => problem_result(problem),
    }
}

/// Reads one private run's live cards and state. Private approvals stay out of
/// the global inbox and are rendered only here through the existing cards.
#[tauri::command(async)]
pub fn private_approvals(run_id: String, state: State<'_, AppState>) -> Value {
    let client = match resolve_client(&state, true) {
        Ok(client) => client,
        Err(error) => return error,
    };
    let encoded = encode_query(&run_id);
    let detail = client
        .request_problem(
            "GET",
            &format!("/v1/runs/{encoded}/detail"),
            None,
            APPROVAL_TIMEOUT,
        )
        .ok();
    let run = detail
        .as_ref()
        .and_then(|value| value.get("run"))
        .cloned()
        .unwrap_or(Value::Null);
    match client.request_problem(
        "GET",
        &format!("/v1/approvals?run_id={encoded}"),
        None,
        APPROVAL_TIMEOUT,
    ) {
        Ok(list) => {
            let cards: Vec<Value> = list
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .map(|approval| crate::approvals::private_card(approval, detail.as_ref()))
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "available": true,
                "run_id": run_id,
                "cards": cards,
                "run": run,
            })
        }
        Err(problem) => json!({
            "available": false,
            "run_id": run_id,
            "cards": [],
            "run": run,
            "reason": problem.text(),
            "code": problem.code,
        }),
    }
}

/// Closes the main window without ending background work when the user's
/// preference keeps assistants running; otherwise shuts the engine down.
#[tauri::command(async)]
pub fn window_close_or_hide(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let keep_running = preferences::load_preferences(&state.app_data)
        .map(|prefs| prefs.general.keep_running_on_close)
        .unwrap_or(true);
    crate::commands_voice::release(&state);
    if keep_running {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.hide();
        }
        return Ok(json!({ "action": "hidden" }));
    }
    crate::commands_run::shutdown(&state);
    app.exit(0);
    Ok(json!({ "action": "exited" }))
}

/// Quits Hutch immediately after run shutdown; the client confirms first when
/// a job is active.
#[tauri::command(async)]
pub fn app_quit_now(app: AppHandle, state: State<'_, AppState>) -> Value {
    crate::commands_run::shutdown(&state);
    app.exit(0);
    json!({ "quit": true })
}
