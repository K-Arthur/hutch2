//! Live run watch over the C1 server-sent event stream.
//!
//! The reader keeps the last applied run sequence and reconnects with
//! `?after=<run_seq>` after a drop. Only record and state events are
//! forwarded; approval records are absent from the stream and arrive as run
//! state instead. On the terminal state the watch stops.

use std::io::Read;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};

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
    ) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let watched = run_id.clone();
        let handle = thread::spawn(move || {
            follow_loop(app, base_url, token, watched, after, flag);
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
) {
    let mut last = after;
    while !stop.load(Ordering::SeqCst) {
        let outcome = follow_once(
            &base_url,
            &token,
            &run_id,
            last,
            &stop,
            &mut |payload| {
                let _ = app.emit("run-watch", payload);
            },
            &mut last,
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
    let mut last_arg = after;
    if *last > last_arg {
        last_arg = *last;
    }
    let path = format!("/v1/runs/{run_id}/events?after={last_arg}");
    let stream = match daemon_client::stream_request(base_url, &path, token) {
        Ok(stream) => stream,
        Err(_) => return StreamOutcome::Disconnected,
    };
    read_stream(stream, stop, emit, last)
}

fn read_stream(
    mut stream: TcpStream,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Value),
    last: &mut u32,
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
                        && let Some(outcome) = handle_event(&event, emit, last)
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
        "record" => {
            if let Some(seq) = data.get("run_seq").and_then(Value::as_u64) {
                *last = u32::try_from(seq).unwrap_or(u32::MAX);
            }
            emit(json!({"kind": "record", "data": data}));
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::thread;

    fn serve_once(response: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("listener");
        let port = listener.local_addr().expect("addr").port();
        let handle = thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut buffer = [0u8; 4096];
            let read = socket.read(&mut buffer).expect("read");
            socket.write_all(response.as_bytes()).expect("write");
            String::from_utf8_lossy(&buffer[..read]).to_string()
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    #[test]
    fn follows_records_and_stops_on_terminal_state() {
        let response: &'static str = Box::leak(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n\
             event: state\ndata: {\"run_id\":\"run-1\",\"state\":\"running\",\"terminal\":false}\n\n\
             event: record\nid: 9\ndata: {\"seq\":9,\"run_seq\":2,\"type\":\"tool.proposed\"}\n\n\
             event: state\ndata: {\"run_id\":\"run-1\",\"state\":\"completed\",\"terminal\":true}\n\n"
                .to_string()
                .into_boxed_str(),
        );
        let (base, server) = serve_once(response);
        let stop = AtomicBool::new(false);
        let mut events = Vec::new();
        let mut last = 0u32;
        let outcome = follow_once(
            &base,
            "token",
            "run-1",
            0,
            &stop,
            &mut |value| {
                events.push(value);
            },
            &mut last,
        );
        assert_eq!(outcome, StreamOutcome::Terminal);
        assert_eq!(last, 2);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0]["data"]["state"], "running");
        assert_eq!(events[1]["data"]["type"], "tool.proposed");
        assert_eq!(events[2]["data"]["terminal"], true);
        let request = server.join().expect("server");
        assert!(request.contains("GET /v1/runs/run-1/events?after=0 HTTP/1.1"));
        assert!(request.contains("Authorization: Bearer token"));
        assert!(request.contains("Accept: text/event-stream"));
    }

    #[test]
    fn reconnect_uses_the_last_applied_run_sequence() {
        let response: &'static str = Box::leak(
            "HTTP/1.1 200 OK\r\n\r\n\
             event: state\ndata: {\"run_id\":\"run-1\",\"state\":\"running\",\"terminal\":false}\n\n"
                .to_string()
                .into_boxed_str(),
        );
        let (base, server) = serve_once(response);
        let stop = AtomicBool::new(false);
        let mut last = 7u32;
        let _ = follow_once(&base, "token", "run-1", 0, &stop, &mut |_| {}, &mut last);
        let request = server.join().expect("server");
        assert!(request.contains("?after=7 HTTP/1.1"));
    }

    #[test]
    fn non_200_stream_is_a_disconnect() {
        let response: &'static str = Box::leak(
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 2\r\n\r\n{}"
                .to_string()
                .into_boxed_str(),
        );
        let (base, server) = serve_once(response);
        let stop = AtomicBool::new(false);
        let mut last = 0u32;
        let mut events = Vec::new();
        let outcome = follow_once(
            &base,
            "token",
            "run-1",
            0,
            &stop,
            &mut |value| {
                events.push(value);
            },
            &mut last,
        );
        assert_eq!(outcome, StreamOutcome::Disconnected);
        assert!(events.is_empty());
        let _ = server.join();
        assert_eq!(last, 0);
    }

    #[test]
    fn header_split_across_reads_is_handled() {
        let mut buffer = b"HTTP/1.1 200 OK\r\n".to_vec();
        assert!(take_headers(&buffer).is_none());
        buffer.extend_from_slice(b"\r\nbody");
        let (ok, rest) = take_headers(&buffer).expect("headers");
        assert!(ok);
        assert_eq!(rest, b"body");
    }
}
