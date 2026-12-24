use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::channel::DaemonClient;

pub struct RunStream {
    run_id: String,
    stop: Arc<AtomicBool>,
    last: Arc<AtomicU32>,
    handle: Option<JoinHandle<()>>,
}

/// The live daemon view, with an explicit connection phase:
/// `connecting`, `connected`, `disconnected` or `error`. It never falls back
/// to an on-disk status file, so an unreachable daemon is never shown as a
/// normal engine state.
pub fn daemon_view(state: &AppState) -> Value {
    let service_error = state
        .service_error
        .lock()
        .ok()
        .and_then(|slot| slot.clone());
    let client = state
        .channel
        .lock()
        .ok()
        .and_then(|channel| channel.clone());
    if let Some(client) = client {
        return match client.status() {
            Ok(mut view) => {
                if let Some(map) = view.as_object_mut() {
                    map.insert("connection".to_string(), json!("connected"));
                    map.insert("source".to_string(), json!("channel"));
                    map.insert("channel".to_string(), json!(true));
                }
                view
            }
            Err(error) => connection_error_view(format!(
                "The live daemon service stopped answering: {error}. Choose Retry to reconnect."
            )),
        };
    }
    if let Some(error) = service_error {
        return connection_error_view(error);
    }
    if state.connecting.load(Ordering::SeqCst) {
        return connection_view(
            "connecting",
            "Connecting to daemon",
            "Starting the local Hutch daemon service…",
        );
    }
    connection_view(
        "disconnected",
        "Daemon disconnected",
        "The local Hutch daemon service is not connected. Choose Retry to start it.",
    )
}
fn connection_error_view(error: String) -> Value {
    let mut view = connection_view(
        "error",
        "Daemon connection failed",
        &format!("{error} Choose Retry to try again."),
    );
    if let Some(map) = view.as_object_mut() {
        map.insert("service_error".to_string(), json!(error));
    }
    view
}
fn connection_view(connection: &str, word: &str, detail: &str) -> Value {
    json!({
        "connection": connection,
        "state": connection,
        "word": word,
        "detail": detail,
        "channel": false,
        "source": "none",
        "intended": Value::Null,
        "pid": Value::Null,
        "failure": Value::Null,
        "log_path": Value::Null,
        "restart_count": 0,
    })
}

pub fn shutdown(state: &AppState) {
    let _ = stop_stream(state);
    crate::commands_voice::shutdown(state);
    crate::onboarding::stop_practice(state);
    let service = state
        .service
        .lock()
        .ok()
        .and_then(|mut service| service.take());
    if let Some(mut service) = service {
        service.shutdown();
    }
}
#[tauri::command(async)]
pub fn daemon_start(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    if !crate::service::channel_answers(&app) {
        crate::service::retry_connection(&app, &state.app_data)?;
    }
    let client = client_wait(&state, Duration::from_secs(5))?;
    let view = client.post(
        "/v1/daemon/start",
        Some(&json!({})),
        Duration::from_secs(30),
    )?;
    let mut view = view;
    if let Some(map) = view.as_object_mut() {
        map.insert("connection".to_string(), json!("connected"));
        map.insert("source".to_string(), json!("channel"));
        map.insert("channel".to_string(), json!(true));
    }
    let _ = app.emit("daemon-status", &view);
    Ok(view)
}

#[tauri::command(async)]
pub fn daemon_retry(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    crate::service::retry_connection(&app, &state.app_data)?;
    let view = daemon_view(&state);
    let _ = app.emit("daemon-status", &view);
    Ok(view)
}

#[tauri::command(async)]
pub fn daemon_stop(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client(&state)?;
    let view = client.post("/v1/daemon/stop", Some(&json!({})), Duration::from_secs(30))?;
    let _ = app.emit("daemon-status", &view);
    Ok(view)
}

#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn create_run(
    assistant_id: String,
    prompt: String,
    model_override: Option<String>,
    provider: Option<String>,
    chat_id: Option<String>,
    chat_title: Option<String>,
    persistent: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client(&state)?;
    let mut body = json!({ "prompt": prompt, "bot_id": assistant_id });
    if let Some(map) = body.as_object_mut() {
        if let Some(model) = model_override.filter(|s| !s.trim().is_empty()) {
            map.insert("model_override".to_string(), json!(model));
        }
        if let Some(prov) = provider.filter(|s| !s.trim().is_empty()) {
            map.insert("provider".to_string(), json!(prov));
        }
        if let Some(flag) = persistent {
            map.insert("persistent".to_string(), json!(flag));
        }
    }
    let result = client.post("/v1/runs", Some(&body), Duration::from_secs(10))?;
    if let Some(run_id) = result.get("id").and_then(Value::as_str)
        && let Some(chat_key) = chat_id.as_deref()
    {
        crate::real_chats::link_chat_run(
            &state.app_data,
            chat_key,
            run_id,
            &prompt,
            &assistant_id,
            chat_title.as_deref().unwrap_or(""),
        )?;
    }
    state.presence_wake.notify();
    Ok(result)
}

#[tauri::command(async)]
pub fn decide_approval(
    approval_id: String,
    decision: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_wait(&state, Duration::from_secs(2))?;
    client.post(
        &format!("/v1/approvals/{approval_id}/decision"),
        Some(&json!({ "decision": decision })),
        Duration::from_secs(10),
    )
}

#[tauri::command(async)]
pub fn cancel_run(run_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client(&state)?;
    client.post(
        &format!("/v1/runs/{run_id}/cancel"),
        Some(&json!({})),
        Duration::from_secs(10),
    )
}

#[tauri::command(async)]
pub fn run_detail(run_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_wait(&state, Duration::from_secs(2))?;
    client.get(&format!("/v1/runs/{run_id}/detail"), Duration::from_secs(5))
}

#[tauri::command(async)]
pub fn list_runs(limit: Option<u32>, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_wait(&state, Duration::from_secs(2))?;
    let path = format!("/v1/runs?limit={}", limit.unwrap_or(50).clamp(1, 200));
    client.get(&path, Duration::from_secs(5))
}

#[tauri::command(async)]
pub fn subscribe_run(
    app: AppHandle,
    state: State<'_, AppState>,
    run_id: String,
    after: u32,
) -> Result<Value, String> {
    stop_stream(&state)?;
    let client = client(&state)?;
    let stop = Arc::new(AtomicBool::new(false));
    let last = Arc::new(AtomicU32::new(after));
    let handle = spawn_stream(
        app,
        client,
        run_id.clone(),
        after,
        Arc::clone(&stop),
        Arc::clone(&last),
    );
    *state
        .run_stream
        .lock()
        .map_err(|error| format!("the run stream is unavailable: {error}"))? = Some(RunStream {
        run_id,
        stop,
        last,
        handle: Some(handle),
    });
    Ok(json!({ "subscribed": true, "after": after }))
}

#[tauri::command(async)]
pub fn unsubscribe_run(state: State<'_, AppState>) -> Result<Value, String> {
    stop_stream(&state)?;
    Ok(json!({ "subscribed": false }))
}

#[tauri::command(async)]
pub fn selftest_drop_run_stream(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let (run_id, cursor) = {
        let slot = state
            .run_stream
            .lock()
            .map_err(|error| format!("the run stream is unavailable: {error}"))?;
        let stream = slot
            .as_ref()
            .ok_or_else(|| "no run stream is active".to_string())?;
        (stream.run_id.clone(), stream.last.load(Ordering::SeqCst))
    };
    stop_stream(&state)?;
    thread::sleep(Duration::from_millis(300));
    subscribe_run(app, state, run_id, cursor)
}

pub(crate) fn client(state: &AppState) -> Result<DaemonClient, String> {
    state
        .channel
        .lock()
        .map_err(|error| format!("the channel is unavailable: {error}"))?
        .clone()
        .ok_or_else(|| {
            "The Hutch daemon service is not connected. Choose Retry to start it.".to_string()
        })
}

pub(crate) fn client_wait(state: &AppState, timeout: Duration) -> Result<DaemonClient, String> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match client(state) {
            Ok(client) => return Ok(client),
            Err(error) => {
                if std::time::Instant::now() >= deadline {
                    return Err(error);
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn stop_stream(state: &AppState) -> Result<(), String> {
    let stream = state
        .run_stream
        .lock()
        .map_err(|error| format!("the run stream is unavailable: {error}"))?
        .take();
    if let Some(mut stream) = stream {
        stream.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = stream.handle.take() {
            let _ = handle.join();
        }
    }
    Ok(())
}

fn spawn_stream(
    app: AppHandle,
    client: DaemonClient,
    run_id: String,
    after: u32,
    stop: Arc<AtomicBool>,
    last: Arc<AtomicU32>,
) -> JoinHandle<()> {
    thread::spawn(move || stream_loop(app, client, run_id, after, stop, last))
}

fn stream_loop(
    app: AppHandle,
    client: DaemonClient,
    run_id: String,
    mut cursor: u32,
    stop: Arc<AtomicBool>,
    last: Arc<AtomicU32>,
) {
    while !stop.load(Ordering::SeqCst) {
        match client.connect_stream(&format!("/v1/runs/{run_id}/events?after={cursor}")) {
            Ok(stream) => {
                read_stream(&app, stream, &stop, &mut cursor, &last);
            }
            Err(error) => {
                let _ = app.emit("run-error", json!({ "message": error, "retrying": true }));
            }
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(300));
    }
}

fn read_stream(
    app: &AppHandle,
    stream: std::net::TcpStream,
    stop: &Arc<AtomicBool>,
    cursor: &mut u32,
    last: &Arc<AtomicU32>,
) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut event = String::new();
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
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
                    if event == "state" {
                        let _ = app.emit("run-state", &value);
                    } else {
                        if let Some(seq) = value.get("run_seq").and_then(Value::as_u64)
                            && let Ok(seq) = u32::try_from(seq)
                        {
                            *cursor = seq;
                            last.store(seq, Ordering::SeqCst);
                        }
                        let _ = app.emit("run-record", &value);
                    }
                }
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => return,
        }
    }
}
