use std::io::{BufRead, BufReader};
use std::sync::Condvar;
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;
use crate::channel::DaemonClient;
use crate::commands_run::{client, client_wait};

const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(3);
const IDLE_POLL: Duration = Duration::from_millis(250);
const RETRY_WAIT: Duration = Duration::from_millis(500);
const NO_CLIENT_WAIT: Duration = Duration::from_secs(3600);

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

    pub fn wait(&self, duration: Duration) -> bool {
        if let Ok(guard) = self.marker.lock() {
            let seen = *guard;
            if let Ok((_, timeout)) = self
                .signal
                .wait_timeout_while(guard, duration, |current| *current == seen)
            {
                return !timeout.timed_out();
            }
        }
        false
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
    let mut runs = client.get_cached("/v1/runs?limit=200", SNAPSHOT_TIMEOUT)?;
    let mut approvals = client.get_cached("/v1/approvals?state=pending", SNAPSHOT_TIMEOUT)?;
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
        if let Ok(detail) = client.get_cached(&path, SNAPSHOT_TIMEOUT)
            && let Some(run) = detail.get("run").cloned()
        {
            list.push(run);
        }
    }
}

#[tauri::command(async)]
pub fn presence_snapshot(state: State<'_, AppState>) -> Value {
    let client = if channel_expected() {
        client_wait(&state, Duration::from_secs(2))
    } else {
        client(&state)
    };
    match client {
        Ok(client) => locked_snapshot(state.inner(), &client, false).unwrap_or_else(unavailable),
        Err(error) => unavailable(error),
    }
}

/// Serialises boot/command and monitor snapshots so a shared read cache is
/// filled once rather than raced; optionally clears the cache first.
fn locked_snapshot(
    state: &AppState,
    client: &DaemonClient,
    invalidate: bool,
) -> Result<Value, String> {
    let _guard = state.presence_lock.lock();
    if invalidate {
        client.invalidate_cache();
    }
    snapshot(client)
}

pub fn start_monitor(app: AppHandle) {
    std::thread::spawn(move || monitor_loop(app));
}

fn monitor_loop(app: AppHandle) {
    let mut last = String::new();
    let mut first_snapshot = true;
    loop {
        let client = {
            let state = app.state::<AppState>();
            state.channel.lock().ok().and_then(|slot| slot.clone())
        };
        let Some(client) = client else {
            wait_for_wake(&app, NO_CLIENT_WAIT);
            continue;
        };
        let payload = {
            let state = app.state::<AppState>();
            let outcome = locked_snapshot(&state, &client, !first_snapshot);
            first_snapshot = false;
            outcome.unwrap_or_else(unavailable)
        };
        emit_if_changed(&app, &payload, &mut last);
        if let Some(run_id) = active_run(&payload) {
            if !follow_run(&app, &client, &run_id, &mut last) {
                wait_for_wake(&app, RETRY_WAIT);
            }
        } else {
            wait_for_idle_change(&app);
        }
    }
}

fn wait_for_wake(app: &AppHandle, duration: Duration) -> bool {
    let state = app.state::<AppState>();
    state.presence_wake.wait(duration)
}

fn transcript_stamp(app: &AppHandle) -> Option<(u64, u128)> {
    let state = app.state::<AppState>();
    let path = state.app_data.join("transcript").join("events.jsonl");
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis();
    Some((metadata.len(), modified))
}

fn wait_for_idle_change(app: &AppHandle) {
    let baseline = transcript_stamp(app);
    loop {
        if wait_for_wake(app, IDLE_POLL) {
            return;
        }
        if transcript_stamp(app) != baseline {
            return;
        }
    }
}

fn emit_if_changed(app: &AppHandle, payload: &Value, last: &mut String) {
    let encoded = payload.to_string();
    if encoded != *last {
        let _ = app.emit("presence", payload);
        let latest = payload
            .get("runs")
            .and_then(Value::as_array)
            .and_then(|runs| runs.first())
            .map(|run| {
                format!(
                    "{}:{}",
                    run.get("id").and_then(Value::as_str).unwrap_or(""),
                    run.get("state").and_then(Value::as_str).unwrap_or("")
                )
            })
            .unwrap_or_default();
        let approvals = payload
            .get("approvals")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        crate::frame::log(&format!(
            "presence change available={} runs={} approvals={} latest={latest}",
            payload
                .get("available")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            payload
                .get("runs")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or(0),
            approvals
        ));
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
    let state = app.state::<AppState>();
    if let Ok(payload) = locked_snapshot(&state, client, true) {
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
    let mut initial_state = true;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return false,
            Ok(_) => {
                if let Some(done) = handle_stream_line(
                    app,
                    client,
                    line.trim_end(),
                    &mut event,
                    &mut initial_state,
                    last,
                ) {
                    return done;
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                // An idle stream is expected: wait for the next real event
                // instead of re-requesting a full presence snapshot.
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
    initial_state: &mut bool,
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
        if *initial_state {
            *initial_state = false;
            if !terminal {
                return None;
            }
        }
        refresh_presence(app, client, last);
        return terminal.then_some(true);
    }
    if value.get("type").and_then(Value::as_str) == Some("run.ended") {
        refresh_presence(app, client, last);
    }
    None
}
