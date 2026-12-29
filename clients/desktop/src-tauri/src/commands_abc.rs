//! The desktop's bridge to the daemon's agent, conversation and bot package
//! routes (C1 1.11.0).
//!
//! The webview asks for one route at a time. Only GET, POST, PATCH and
//! DELETE under `/v1/agents`, `/v1/agent-templates`, `/v1/conversations`,
//! `/v1/bot-packages` and `/v1/computer`, PUT on `/v1/agents/{id}/computer`
//! and GET on `/v1/runs/{id}/screen` pass, and a path with anything but plain URL
//! characters is refused, so the page cannot reach another route or inject
//! a header. The daemon still authorizes every call. A conversation's event
//! stream is read here and forwarded as `conversation-event`.

use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::channel::DaemonClient;

const TIMEOUT: Duration = Duration::from_secs(30);
const PREFIXES: &[&str] = &[
    "/v1/agents",
    "/v1/agent-templates",
    "/v1/conversations",
    "/v1/bot-packages",
    "/v1/computer",
    "/v1/coding",
];
/// The largest bot package file the app reads, matching the daemon's limit.
const MAX_PACKAGE_BYTES: u64 = 256 * 1024;

static WATCH: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

fn client(state: &AppState) -> Result<DaemonClient, Value> {
    state
        .channel
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .ok_or_else(|| problem("engine_offline", "The Hutch engine is not connected."))
}

fn problem(code: &str, message: &str) -> Value {
    json!({ "status": 0, "code": code, "message": message, "retryable": code == "engine_offline" })
}

/// Whether the webview may send this request.
pub fn allowed(method: &str, path: &str) -> bool {
    let route = path.split('?').next().unwrap_or("");
    let method_ok = matches!(method, "GET" | "POST" | "PATCH" | "DELETE")
        || (method == "PUT" && is_agent_computer(route));
    let clean = path
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"/-_.~?=&%:@".contains(&byte))
        && !path.contains("..");
    let prefixed = PREFIXES
        .iter()
        .any(|prefix| route == *prefix || route.starts_with(&format!("{prefix}/")))
        || (method == "GET" && is_run_screen(route));
    let stream = route.ends_with("/events");
    method_ok && clean && prefixed && !stream
}

/// `/v1/agents/{id}/computer`, the one route the page may PUT.
fn is_agent_computer(route: &str) -> bool {
    matches!(route.split('/').collect::<Vec<_>>().as_slice(), ["", "v1", "agents", id, "computer"] if !id.is_empty())
}

/// `/v1/runs/{id}/screen`, the one run route the page may read.
fn is_run_screen(route: &str) -> bool {
    matches!(route.split('/').collect::<Vec<_>>().as_slice(), ["", "v1", "runs", id, "screen"] if !id.is_empty())
}

#[tauri::command(async)]
pub fn abc_request(
    method: String,
    path: String,
    body: Option<Value>,
    key: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, Value> {
    if !allowed(&method, &path) {
        return Err(problem(
            "route_not_allowed",
            "The app cannot call that route.",
        ));
    }
    if key
        .as_deref()
        .is_some_and(|key| !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Err(problem(
            "invalid_key",
            "The request key must be letters, digits and dashes.",
        ));
    }
    let client = client(&state)?;
    client
        .request_keyed(&method, &path, body.as_ref(), TIMEOUT, key.as_deref())
        .map_err(|problem| problem.to_json())
}

/// Reads a bot package file the person picked, up to the daemon's limit.
#[tauri::command(async)]
pub fn bot_package_open() -> Result<Value, Value> {
    let path = crate::platform::choose_file().map_err(|error| problem("picker_failed", &error))?;
    let size = std::fs::metadata(&path)
        .map_err(|error| problem("unreadable", &error.to_string()))?
        .len();
    if size > MAX_PACKAGE_BYTES {
        return Err(problem(
            "package_too_large",
            "A bot package is at most 256 KiB.",
        ));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|error| problem("unreadable", &error.to_string()))?;
    let package: Value = serde_json::from_str(&text)
        .map_err(|_| problem("invalid_package", "This file is not a bot package."))?;
    Ok(json!({ "package": package }))
}

/// Saves an exported package where the person chooses.
#[tauri::command(async)]
pub fn bot_package_save(name: String, package: Value) -> Result<Value, Value> {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let default = format!("{safe}.hutchbot.json");
    let Some(path) = crate::platform::choose_save_path(&default, "json")
        .map_err(|error| problem("picker_failed", &error))?
    else {
        return Ok(json!({ "saved": false }));
    };
    let text = serde_json::to_string_pretty(&package)
        .map_err(|error| problem("invalid_package", &error.to_string()))?;
    std::fs::write(&path, text).map_err(|error| problem("write_failed", &error.to_string()))?;
    Ok(json!({ "saved": true, "path": path }))
}

/// Brings the desktop's earlier chats (`desktop/chats.json`) into persistent
/// conversations. The daemon keys each import, so running it again changes
/// nothing; the local file is left as it is.
#[tauri::command(async)]
pub fn conversations_import_desktop(state: State<'_, AppState>) -> Result<Value, Value> {
    let chats = crate::real_chats::load_local_chats(&state.app_data);
    if chats.is_empty() {
        return Ok(json!({ "imported": [], "already_imported": [], "skipped": [] }));
    }
    let body = json!({ "source": "desktop", "chats": chats });
    client(&state)?
        .request_keyed(
            "POST",
            "/v1/conversations/import",
            Some(&body),
            TIMEOUT,
            None,
        )
        .map_err(|problem| problem.to_json())
}

/// Streams one conversation's events from `after`; a new watch ends the
/// previous one. Reconnects resume from the last `conv_seq` seen.
#[tauri::command(async)]
pub fn conversation_watch(
    conversation_id: String,
    after: u64,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, Value> {
    let safe = conversation_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !safe {
        return Err(problem("invalid_id", "That is not a conversation id."));
    }
    let client = client(&state)?;
    let stop = Arc::new(AtomicBool::new(false));
    if let Ok(mut slot) = WATCH.lock()
        && let Some(previous) = slot.replace(Arc::clone(&stop))
    {
        previous.store(true, Ordering::SeqCst);
    }
    std::thread::spawn(move || watch_loop(app, client, conversation_id, after, stop));
    Ok(json!({ "watching": true }))
}

#[tauri::command(async)]
pub fn conversation_unwatch() -> Value {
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
    id: String,
    mut after: u64,
    stop: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::SeqCst) {
        let path = format!("/v1/conversations/{id}/events?after={after}");
        match client.connect_stream(&path) {
            Ok(stream) => read_events(&app, &id, stream, &stop, &mut after),
            Err(error) => {
                let _ = app.emit("conversation-event", json!({ "conversation_id": id, "event": "disconnected", "data": { "message": error } }));
            }
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn read_events(
    app: &AppHandle,
    id: &str,
    stream: std::net::TcpStream,
    stop: &AtomicBool,
    after: &mut u64,
) {
    let mut reader = BufReader::new(stream);
    let (mut line, mut event) = (String::new(), String::new());
    while !stop.load(Ordering::SeqCst) {
        line.clear();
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
                    if let Some(seq) = value
                        .get("payload")
                        .and_then(|p| p.get("conv_seq"))
                        .and_then(Value::as_u64)
                    {
                        *after = (*after).max(seq);
                    }
                    let _ = app.emit(
                        "conversation-event",
                        json!({ "conversation_id": id, "event": event, "data": value }),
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
    use super::allowed;

    #[test]
    fn only_agent_conversation_and_package_routes_pass() {
        assert!(allowed("GET", "/v1/agents"));
        assert!(allowed("PATCH", "/v1/agents/mail"));
        assert!(allowed("POST", "/v1/conversations/conv-1/messages"));
        assert!(allowed("GET", "/v1/conversations?limit=50&archived=false"));
        assert!(allowed("POST", "/v1/bot-packages/review"));
        assert!(!allowed("GET", "/v1/agentsx"));
        assert!(!allowed("GET", "/v1/runs"));
        assert!(!allowed("PUT", "/v1/agents/mail"));
        assert!(!allowed("GET", "/v1/agents/../runs"));
        assert!(!allowed("GET", "/v1/agents/a\r\nX-Evil: 1"));
        assert!(!allowed("GET", "/v1/agents/a b"));
        assert!(!allowed("GET", "/v1/conversations/conv-1/events"));
    }

    #[test]
    fn the_computer_use_routes_pass_and_nothing_else_of_runs() {
        assert!(allowed("GET", "/v1/computer/diagnostics"));
        assert!(allowed("POST", "/v1/computer/diagnostics/refresh"));
        assert!(allowed("GET", "/v1/computer/sessions"));
        assert!(allowed("POST", "/v1/computer/sessions/research/stop"));
        assert!(allowed("GET", "/v1/agents/research/computer"));
        assert!(allowed("PUT", "/v1/agents/research/computer"));
        assert!(allowed(
            "POST",
            "/v1/agents/research/computer/profile/clear"
        ));
        assert!(allowed("GET", "/v1/computer/grants"));
        assert!(allowed("POST", "/v1/computer/grants/run-1/end"));
        assert!(allowed("POST", "/v1/agents/research/computer/sites"));
        assert!(allowed("POST", "/v1/agents/research/computer/sites/remove"));
        assert!(allowed("GET", "/v1/runs/run-1/screen"));
        assert!(!allowed("POST", "/v1/runs/run-1/screen"));
        assert!(!allowed("POST", "/v1/runs/run-1/cancel"));
        assert!(!allowed("GET", "/v1/runs/run-1/transcript"));
        assert!(!allowed("GET", "/v1/runs/a/b/screen"));
        assert!(!allowed("PUT", "/v1/agents/research"));
        assert!(!allowed("PUT", "/v1/computer/sessions"));
    }
}
