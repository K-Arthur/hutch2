//! `/v1/voice/*` bridge for the desktop shell. Every call goes through the
//! daemon loopback channel; errors keep the daemon code so the UI can explain
//! missing models or devices without dead buttons.

use std::time::Duration;

use serde_json::{Map, Value, json};
use tauri::{AppHandle, State};

use crate::AppState;
use crate::commands_run::client_wait;
use crate::commands_voice_stream;

const SHORT_TIMEOUT: Duration = Duration::from_secs(4);
const DEVICE_TIMEOUT: Duration = Duration::from_secs(8);
const START_TIMEOUT: Duration = Duration::from_secs(35);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(10);
const START_FIELDS: [&str; 12] = [
    "mode",
    "session_mode",
    "bot_id",
    "private",
    "voice",
    "asr_model",
    "tts_model",
    "device_in",
    "device_out",
    "provider",
    "model",
    "barge_in",
];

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

fn session_path(session_id: &str, suffix: &str) -> String {
    format!("/v1/voice/sessions/{}{suffix}", encode_segment(session_id))
}

fn remember_session(state: &AppState, value: &Value) {
    let session_id = value.get("session_id").and_then(Value::as_str);
    if let (Some(id), Ok(mut slot)) = (session_id, state.voice_session_id.lock()) {
        *slot = Some(id.to_string());
    }
}

fn clear_session(state: &AppState, session_id: Option<&str>) {
    if let Ok(mut slot) = state.voice_session_id.lock() {
        if let Some(expected) = session_id
            && slot.as_deref() != Some(expected)
        {
            return;
        }
        *slot = None;
    }
}

fn filter_start_request(request: &Value) -> Result<Value, String> {
    let Some(map) = request.as_object() else {
        return Err("invalid_field: request must be a JSON object".to_string());
    };
    let mut body = Map::new();
    for key in START_FIELDS {
        if let Some(value) = map.get(key) {
            body.insert(key.to_string(), value.clone());
        }
    }
    Ok(Value::Object(body))
}

fn clean_device(value: Option<String>) -> Option<String> {
    value
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
}

/// Cheap voice preflight; never spawns the host.
#[tauri::command(async)]
pub fn voice_status(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/voice/status", None, SHORT_TIMEOUT)
}

/// Model catalog, installed state and install jobs.
#[tauri::command(async)]
pub fn voice_models(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/voice/models", None, SHORT_TIMEOUT)
}

/// Starts an explicit opt-in model download/verify job.
#[tauri::command(async)]
pub fn voice_install_model(
    model_id: String,
    source: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let mut body = json!({});
    if let Some(source) = source.filter(|value| !value.trim().is_empty()) {
        body["source"] = json!(source);
    }
    let path = format!("/v1/voice/models/{}/install", encode_segment(&model_id));
    call(&state, "POST", &path, Some(&body), SHORT_TIMEOUT)
}

/// Removes an installed model when no voice session is using it.
#[tauri::command(async)]
pub fn voice_delete_model(model_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/voice/models/{}", encode_segment(&model_id));
    call(&state, "DELETE", &path, None, SHORT_TIMEOUT)?;
    Ok(json!({ "deleted": true, "model_id": model_id }))
}

/// Enumerates audio devices and the saved selection.
#[tauri::command(async)]
pub fn voice_devices(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/voice/devices", None, DEVICE_TIMEOUT)
}

/// Persists the chosen input and output audio devices.
#[tauri::command(async)]
pub fn voice_select_devices(
    input: Option<String>,
    output: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let body = json!({
        "input": clean_device(input),
        "output": clean_device(output),
    });
    call(
        &state,
        "POST",
        "/v1/voice/devices",
        Some(&body),
        SHORT_TIMEOUT,
    )
}

/// Starts the single daemon voice session. The host is spawned lazily by the
/// daemon only for this explicit user action.
#[tauri::command(async)]
pub fn voice_start_session(request: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let body = filter_start_request(&request)?;
    let snapshot = call(
        &state,
        "POST",
        "/v1/voice/sessions",
        Some(&body),
        START_TIMEOUT,
    )?;
    remember_session(&state, &snapshot);
    Ok(snapshot)
}

/// Stops the session, cancels its run, releases audio and stops the SSE stream.
#[tauri::command(async)]
pub fn voice_stop_session(session_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = session_path(&session_id, "");
    let result = call(&state, "DELETE", &path, None, CONTROL_TIMEOUT);
    commands_voice_stream::stop(&state.voice_session_stream);
    clear_session(&state, Some(&session_id));
    match result {
        Ok(value) => Ok(value),
        Err(message) if message.contains("voice_session_not_found") => {
            Ok(json!({ "stopped": true, "session_id": session_id }))
        }
        Err(message) => Err(message),
    }
}

/// Mutes or unmutes the active session microphone.
#[tauri::command(async)]
pub fn voice_mute(
    session_id: String,
    muted: bool,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let body = json!({ "muted": muted });
    let path = session_path(&session_id, "/mute");
    call(&state, "POST", &path, Some(&body), CONTROL_TIMEOUT)
}

/// Manual barge-in: cancels TTS and the active run, then returns to listening.
#[tauri::command(async)]
pub fn voice_interrupt(session_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = session_path(&session_id, "/interrupt");
    call(&state, "POST", &path, Some(&json!({})), CONTROL_TIMEOUT)
}

/// Switches hands-free/push-to-talk behaviour on the active session.
#[tauri::command(async)]
pub fn voice_mode(
    session_id: String,
    mode: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let body = json!({ "mode": mode });
    let path = session_path(&session_id, "/mode");
    call(&state, "POST", &path, Some(&body), CONTROL_TIMEOUT)
}

/// Holds or releases push-to-talk recording.
#[tauri::command(async)]
pub fn voice_talk(
    session_id: String,
    held: bool,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let body = json!({ "held": held });
    let path = session_path(&session_id, "/talk");
    call(&state, "POST", &path, Some(&body), CONTROL_TIMEOUT)
}

/// Snapshot used only for reconnect/recovery; steady state comes from SSE.
#[tauri::command(async)]
pub fn voice_snapshot(session_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = session_path(&session_id, "");
    call(&state, "GET", &path, None, SHORT_TIMEOUT)
}

/// Subscribes to the session SSE stream and forwards events to the webview.
#[tauri::command(async)]
pub fn voice_subscribe_session(
    app: AppHandle,
    session_id: String,
    after: Option<u64>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_wait(&state, Duration::from_secs(2))
        .map_err(|error| format!("channel_unavailable: {error}"))?;
    let path = format!(
        "/v1/voice/sessions/{}/events?after={}",
        encode_segment(&session_id),
        after.unwrap_or(0)
    );
    commands_voice_stream::start(&state.voice_session_stream, app, client, path, "session")
}

/// Stops the session SSE reader; the session itself is stopped separately.
#[tauri::command(async)]
pub fn voice_unsubscribe_session(state: State<'_, AppState>) -> Result<Value, String> {
    commands_voice_stream::stop(&state.voice_session_stream);
    Ok(json!({ "subscribed": false, "stream": "session" }))
}

/// Subscribes to the global voice model install SSE progress stream.
#[tauri::command(async)]
pub fn voice_subscribe_models(
    app: AppHandle,
    after: Option<u64>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_wait(&state, Duration::from_secs(2))
        .map_err(|error| format!("channel_unavailable: {error}"))?;
    let path = format!("/v1/voice/events?after={}", after.unwrap_or(0));
    commands_voice_stream::start(&state.voice_model_stream, app, client, path, "model")
}

/// Stops the global model progress SSE reader.
#[tauri::command(async)]
pub fn voice_unsubscribe_models(state: State<'_, AppState>) -> Result<Value, String> {
    commands_voice_stream::stop(&state.voice_model_stream);
    Ok(json!({ "subscribed": false, "stream": "model" }))
}

/// Releases any live voice session and streams on window close or app exit.
pub fn release(state: &AppState) {
    let _ = voice_unsubscribe_impl(state);
    let session_id = state
        .voice_session_id
        .lock()
        .ok()
        .and_then(|mut slot| slot.take());
    if let Some(id) = session_id
        && let Ok(client) = crate::commands_run::client(state)
    {
        let path = session_path(&id, "");
        let _ = client.request_problem("DELETE", &path, None, Duration::from_secs(2));
    }
}

fn voice_unsubscribe_impl(state: &AppState) -> Result<(), String> {
    commands_voice_stream::stop(&state.voice_session_stream);
    commands_voice_stream::stop(&state.voice_model_stream);
    Ok(())
}

/// App-exit cleanup shared with `commands_run::shutdown`.
pub fn shutdown(state: &AppState) {
    release(state);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn start_request_forwards_barge_in_and_drops_unknown_fields() {
        let body = filter_start_request(&json!({
            "mode": "local",
            "session_mode": "push_to_talk",
            "barge_in": false,
            "shell_command": "rm -rf /",
        }))
        .expect("filtered");
        assert_eq!(body.get("barge_in"), Some(&json!(false)));
        assert_eq!(body.get("session_mode"), Some(&json!("push_to_talk")));
        assert!(body.get("shell_command").is_none());
    }
}
