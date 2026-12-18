//! Live run watch over the C1 server-sent event stream.
//!
//! The reader keeps the last applied run sequence in memory and persists it per
//! run through [`crate::cursors`], reconnecting with `?after=<run_seq>` and
//! skipping any record already applied even if a server replays it. Only
//! record and state events are forwarded; approval records are absent from the
//! stream and arrive as run state instead. On the terminal state the watch
//! stops.

use std::io::Read;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};

use crate::cursors::StreamCursor;
use crate::daemon_client;
use crate::sse::{self, SseParser};

const MAX_EVENT_BYTES: usize = 4 * 1024 * 1024;
const RETRY_DELAY: Duration = Duration::from_millis(1500);
const RETRY_SLICE: Duration = Duration::from_millis(100);

/// Outcome of one stream connection attempt.
#[derive(Debug, PartialEq, Eq)]
pub enum StreamOutcome {
    Terminal,
    Disconnected,
}

struct WatchControl {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

/// Holds the single active run-watch thread for the shell.
#[derive(Default)]
pub struct WatchState {
    current: Mutex<Option<WatchControl>>,
}

impl WatchState {
    /// Stop any active watch before starting a new one.
    pub fn start(
        &self,
        app: AppHandle,
        base_url: String,
        token: String,
        run_id: String,
        after: u32,
        cursor_dir: Option<PathBuf>,
    ) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let watched = run_id.clone();
        let cursor = StreamCursor::new(cursor_dir, run_id);
        let handle = thread::spawn(move || {
            follow_loop(app, base_url, token, watched, after, flag, cursor);
        });
        if let Ok(mut current) = self.current.lock() {
            *current = Some(WatchControl {
                stop,
                handle: Some(handle),
            });
        }
    }

    /// Stop the active watch and wait for its socket loop to leave.
    pub fn stop(&self) {
        let control = self.current.lock().ok().and_then(|mut slot| slot.take());
        if let Some(mut control) = control {
            control.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = control.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

fn follow_loop(
    app: AppHandle,
    base_url: String,
    token: String,
    run_id: String,
    after: u32,
    stop: Arc<AtomicBool>,
    cursor: StreamCursor,
) {
    let mut last = after;
    while !stop.load(Ordering::SeqCst) {
        let outcome = follow_once_inner(
            &base_url,
            &token,
            &run_id,
            last,
            &stop,
            &mut |payload| {
                let _ = app.emit("run-watch", payload);
            },
            &mut last,
            Some(&cursor),
        );
        if outcome == StreamOutcome::Terminal {
            break;
        }
        let payload = json!({"kind": "disconnected"});
        let _ = app.emit("run-watch", &payload);
        if wait_or_stop(&stop) {
            break;
        }
    }
}

fn wait_or_stop(stop: &AtomicBool) -> bool {
    let mut waited = 0u64;
    while waited < RETRY_DELAY.as_millis() as u64 {
        if stop.load(Ordering::SeqCst) {
            return true;
        }
        thread::sleep(RETRY_SLICE);
        waited += RETRY_SLICE.as_millis() as u64;
    }
    stop.load(Ordering::SeqCst)
}

/// Read one SSE connection to completion or disconnect. `last` is the last
/// applied `run_seq` and is used as the reconnect cursor.
pub fn follow_once(
    base_url: &str,
    token: &str,
    run_id: &str,
    after: u32,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Value),
    last: &mut u32,
) -> StreamOutcome {
    follow_once_inner(base_url, token, run_id, after, stop, emit, last, None)
}

/// Same as [`follow_once`] but resumes from and persists the durable cursor.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn follow_once_resumable(
    base_url: &str,
    token: &str,
    run_id: &str,
    after: u32,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Value),
    last: &mut u32,
    cursor: &StreamCursor,
) -> StreamOutcome {
    follow_once_inner(
        base_url,
        token,
        run_id,
        after,
        stop,
        emit,
        last,
        Some(cursor),
    )
}

#[allow(clippy::too_many_arguments)]
fn follow_once_inner(
    base_url: &str,
    token: &str,
    run_id: &str,
    after: u32,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Value),
    last: &mut u32,
    cursor: Option<&StreamCursor>,
) -> StreamOutcome {
    let mut last_arg = after.max(*last);
    if let Some(cursor) = cursor {
        match cursor.load() {
            Ok(saved) => last_arg = last_arg.max(saved),
            Err(error) => {
                eprintln!("hutch watch: cannot read the run cursor: {error}");
                return StreamOutcome::Disconnected;
            }
        }
    }
    *last = last_arg;
    let path = format!("/v1/runs/{run_id}/events?after={last_arg}");
    let stream = match daemon_client::stream_request(base_url, &path, token) {
        Ok(stream) => stream,
        Err(_) => return StreamOutcome::Disconnected,
    };
    read_stream(stream, stop, emit, last, cursor)
}

fn read_stream(
    mut stream: TcpStream,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Value),
    last: &mut u32,
    cursor: Option<&StreamCursor>,
) -> StreamOutcome {
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut header_done = false;
    let mut parser = SseParser::default();
    while !stop.load(Ordering::SeqCst) {
        match stream.read(&mut chunk) {
            Ok(0) => return StreamOutcome::Disconnected,
            Ok(read) => {
                buffer.extend_from_slice(&chunk[..read]);
                if buffer.len() > MAX_EVENT_BYTES {
                    return StreamOutcome::Disconnected;
                }
                if !header_done {
                    let Some((ok, rest)) = take_headers(&buffer) else {
                        continue;
                    };
                    if !ok {
                        return StreamOutcome::Disconnected;
                    }
                    buffer = rest;
                    header_done = true;
                }
                for line in sse::drain_lines(&mut buffer) {
                    if let Some(event) = parser.push_line(&line)
                        && let Some(outcome) = handle_event(&event, emit, last, cursor)
                    {
                        return outcome;
                    }
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return StreamOutcome::Disconnected,
        }
    }
    StreamOutcome::Disconnected
}

/// Consume the HTTP response head; returns whether the status was 200 and the
/// remaining body bytes.
pub fn take_headers(buffer: &[u8]) -> Option<(bool, Vec<u8>)> {
    let split = buffer.windows(4).position(|window| window == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&buffer[..split]).to_string();
    let ok = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .is_some_and(|status| status == "200");
    let rest = buffer[split + 4..].to_vec();
    Some((ok, rest))
}

fn handle_event(
    event: &sse::SseEvent,
    emit: &mut dyn FnMut(Value),
    last: &mut u32,
    cursor: Option<&StreamCursor>,
) -> Option<StreamOutcome> {
    let data: Value = serde_json::from_str(&event.data).ok()?;
    match event.event.as_str() {
        "state" => {
            let terminal = data
                .get("terminal")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            emit(json!({"kind": "state", "data": data}));
            terminal.then_some(StreamOutcome::Terminal)
        }
        "record" => handle_record(data, emit, last, cursor),
        _ => None,
    }
}

fn handle_record(
    data: Value,
    emit: &mut dyn FnMut(Value),
    last: &mut u32,
    cursor: Option<&StreamCursor>,
) -> Option<StreamOutcome> {
    if let Some(seq) = data
        .get("run_seq")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
    {
        if seq <= *last {
            return None;
        }
        if let Some(cursor) = cursor
            && let Err(error) = cursor.record(seq)
        {
            eprintln!("hutch watch: cannot persist the run cursor: {error}");
            return Some(StreamOutcome::Disconnected);
        }
        *last = seq;
    }
    emit(json!({"kind": "record", "data": data}));
    None
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
