use std::io::{BufRead, BufReader};
use std::sync::Condvar;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;
use crate::channel::DaemonClient;
use crate::commands_run::{client, client_wait};

const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(3);
const DISCOVERY_WAIT: Duration = Duration::from_millis(180);
const RETRY_WAIT: Duration = Duration::from_millis(120);

pub struct Wake {
    marker: Mutex<u64>,
    signal: Condvar,
}

impl Wake {
    pub fn new() -> Self {
        Self {
            marker: Mutex::new(0),
            signal: Condvar::new(),
        }
    }

    pub fn notify(&self) {
        if let Ok(mut marker) = self.marker.lock() {
            *marker = marker.wrapping_add(1);
            self.signal.notify_all();
        }
    }

    pub fn wait(&self, duration: Duration) {
        if let Ok(guard) = self.marker.lock() {
            let seen = *guard;
            let _ = self
                .signal
                .wait_timeout_while(guard, duration, |current| *current == seen);
        }
    }
}

fn channel_expected() -> bool {
    std::env::var_os("HUTCH_DAEMON_URL").is_some()
        || std::env::var_os("HUTCH_NO_DAEMON_SPAWN").is_none()
}

fn unavailable(reason: impl Into<String>) -> Value {
    json!({
        "available": false,
        "reason": reason.into(),
        "runs": [],
        "approvals": [],
    })
}

fn snapshot(client: &DaemonClient) -> Result<Value, String> {
    let mut runs = client.get("/v1/runs?limit=200", SNAPSHOT_TIMEOUT)?;
    let mut approvals = client.get("/v1/approvals?state=pending", SNAPSHOT_TIMEOUT)?;
    if let Some(list) = approvals.as_array_mut() {
        list.retain(|approval| {
            !approval
                .get("run_id")
                .and_then(Value::as_str)
                .is_some_and(|run_id| run_id.starts_with("private-"))
        });
    }
    add_approval_runs(client, &mut runs, &approvals);
    Ok(json!({
        "available": true,
        "runs": runs,
        "approvals": approvals,
    }))
}

fn add_approval_runs(client: &DaemonClient, runs: &mut Value, approvals: &Value) {
    let Some(list) = runs.as_array_mut() else {
        return;
    };
    let Some(pending) = approvals.as_array() else {
        return;
    };
    for approval in pending {
        let Some(run_id) = approval.get("run_id").and_then(Value::as_str) else {
            continue;
        };
        if list
            .iter()
            .any(|run| run.get("id").and_then(Value::as_str) == Some(run_id))
        {
            continue;
        }
        let path = format!("/v1/runs/{run_id}/detail");
        if let Ok(detail) = client.get(&path, SNAPSHOT_TIMEOUT)
            && let Some(run) = detail.get("run").cloned()
        {
            list.push(run);
        }
    }
}

#[tauri::command]
pub fn presence_snapshot(state: State<'_, AppState>) -> Value {
    let client = if channel_expected() {
        client_wait(&state, Duration::from_secs(2))
    } else {
        client(&state)
    };
    match client {
        Ok(client) => snapshot(&client).unwrap_or_else(unavailable),
        Err(error) => unavailable(error),
    }
}

pub fn start_monitor(app: AppHandle) {
    std::thread::spawn(move || monitor_loop(app));
}

fn monitor_loop(app: AppHandle) {
    let mut last = String::new();
    loop {
        let client = {
            let state = app.state::<AppState>();
            state.channel.lock().ok().and_then(|slot| slot.clone())
        };
        let Some(client) = client else {
            wait_for_wake(&app, Duration::from_millis(100));
            continue;
        };
        let payload = snapshot(&client).unwrap_or_else(unavailable);
        emit_if_changed(&app, &payload, &mut last);
        if let Some(run_id) = active_run(&payload) {
            if !follow_run(&app, &client, &run_id, &mut last) {
                wait_for_wake(&app, RETRY_WAIT);
            }
        } else {
            wait_for_wake(&app, DISCOVERY_WAIT);
        }
    }
}

fn wait_for_wake(app: &AppHandle, duration: Duration) {
    let state = app.state::<AppState>();
    state.presence_wake.wait(duration);
}

fn emit_if_changed(app: &AppHandle, payload: &Value, last: &mut String) {
    let encoded = payload.to_string();
    if encoded != *last {
        let _ = app.emit("presence", payload);
        *last = encoded;
    }
}

fn active_run(payload: &Value) -> Option<String> {
    let runs = payload.get("runs")?.as_array()?;
    runs.iter()
        .find(|run| run.get("terminal").and_then(Value::as_bool) == Some(false))
        .and_then(|run| run.get("id").and_then(Value::as_str))
        .map(str::to_string)
}

fn follow_run(app: &AppHandle, client: &DaemonClient, run_id: &str, last: &mut String) -> bool {
    let path = format!("/v1/runs/{run_id}/events?after=0");
    match client.connect_stream(&path) {
        Ok(stream) => read_run_stream(app, client, stream, last),
        Err(_) => false,
    }
}

fn refresh_presence(app: &AppHandle, client: &DaemonClient, last: &mut String) {
    if let Ok(payload) = snapshot(client) {
        emit_if_changed(app, &payload, last);
    }
}

fn read_run_stream(
    app: &AppHandle,
    client: &DaemonClient,
    stream: std::net::TcpStream,
    last: &mut String,
) -> bool {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut event = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return false,
            Ok(_) => {
                if let Some(done) =
                    handle_stream_line(app, client, line.trim_end(), &mut event, last)
                {
                    return done;
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                refresh_presence(app, client, last);
            }
            Err(_) => return false,
        }
    }
}

fn handle_stream_line(
    app: &AppHandle,
    client: &DaemonClient,
    text: &str,
    event: &mut String,
    last: &mut String,
) -> Option<bool> {
    if text.is_empty() {
        event.clear();
        return None;
    }
    if let Some(name) = text.strip_prefix("event: ") {
        *event = name.to_string();
        return None;
    }
    let data = text.strip_prefix("data: ")?;
    let value = serde_json::from_str::<Value>(data).ok()?;
    if *event == "state" {
        let terminal = value
            .get("terminal")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        refresh_presence(app, client, last);
        return terminal.then_some(true);
    }
    if value.get("type").and_then(Value::as_str) == Some("run.ended") {
        refresh_presence(app, client, last);
    }
    None
}
