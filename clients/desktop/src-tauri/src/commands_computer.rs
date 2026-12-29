//! The desktop's live view of one assistant's browser. The daemon's SSE
//! carries loopback frames and controller state only while this panel is
//! subscribed; the webview never talks to the browser helper.

use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::channel::DaemonClient;

static WATCH: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

fn problem(code: &str, message: &str) -> Value {
    json!({ "status": 0, "code": code, "message": message, "retryable": false })
}

/// One plain assistant id, encoded into the live view path. Anything else
/// never reaches a URL path.
pub fn live_path(agent_id: &str) -> Result<String, Value> {
    let valid = !agent_id.is_empty()
        && agent_id.len() <= 64
        && agent_id
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphanumeric())
        && agent_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    if !valid {
        return Err(problem(
            "invalid_agent_id",
            "That is not an assistant id this app will watch.",
        ));
    }
    Ok(format!("/v1/computer/sessions/{agent_id}/live"))
}

fn client(state: &AppState) -> Result<DaemonClient, Value> {
    state
        .channel
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .ok_or_else(|| problem("engine_offline", "The Hutch engine is not connected."))
}

#[tauri::command(async)]
pub fn computer_watch(
    agent_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, Value> {
    let path = live_path(&agent_id)?;
    let client = client(&state)?;
    let stop = Arc::new(AtomicBool::new(false));
    if let Ok(mut slot) = WATCH.lock()
        && let Some(previous) = slot.replace(Arc::clone(&stop))
    {
        previous.store(true, Ordering::SeqCst);
    }
    std::thread::spawn(move || watch_loop(app, client, agent_id, path, stop));
    Ok(json!({ "watching": true }))
}

#[tauri::command(async)]
pub fn computer_unwatch() -> Value {
    if let Ok(mut slot) = WATCH.lock()
        && let Some(previous) = slot.take()
    {
        previous.store(true, Ordering::SeqCst);
    }
    json!({ "watching": false })
}

fn watch_loop(
    app: AppHandle,
    client: DaemonClient,
    agent_id: String,
    path: String,
    stop: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::SeqCst) {
        match client.connect_stream(&path) {
            Ok(stream) => read_events(&app, &agent_id, stream, &stop),
            Err(message) => {
                let _ = app.emit(
                    "computer-event",
                    json!({
                        "agentId": agent_id,
                        "event": "disconnected",
                        "data": { "message": message },
                    }),
                );
            }
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn read_events(app: &AppHandle, agent_id: &str, stream: std::net::TcpStream, stop: &AtomicBool) {
    let mut reader = BufReader::new(stream);
    let mut event = String::new();
    while !stop.load(Ordering::SeqCst) {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => return,
            Ok(_) => {
                let text = line.trim_end();
                if text.is_empty() {
                    event.clear();
                } else if let Some(name) = text.strip_prefix("event: ") {
                    event = name.to_string();
                } else if let Some(data) = text.strip_prefix("data: ")
                    && let Ok(value) = serde_json::from_str::<Value>(data)
                {
                    let _ = app.emit(
                        "computer-event",
                        json!({
                            "agentId": agent_id,
                            "event": event,
                            "data": value,
                        }),
                    );
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::live_path;

    #[test]
    fn only_plain_agent_ids_reach_a_live_path() {
        assert_eq!(
            live_path("research").as_deref().ok(),
            Some("/v1/computer/sessions/research/live")
        );
        for bad in ["", "../x", "a/b", "a b", "-x", "a?b"] {
            assert!(live_path(bad).is_err(), "{bad}");
        }
    }
}
