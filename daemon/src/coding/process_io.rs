//! Bounded JSONL reader, secret-scrubbed tracing and server-request dispatch.

use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::scrub::SecretScrubber;

use super::error::CodingError;
use super::process::{Process, ProcessEvent, RequestRouter, lock};
use super::protocol::{self, Incoming};

const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

pub(crate) fn spawn_reader(
    process: Arc<Process>,
    stdout: std::process::ChildStdout,
    scrubber: Arc<SecretScrubber>,
    router: RequestRouter,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            match read_bounded_line(&mut reader) {
                Ok(None) => break,
                Ok(Some(Err(()))) => {
                    let raw = Json::object(vec![("oversized_acp_line", Json::from(true))]);
                    process.trace_line("in", &raw);
                    continue;
                }
                Ok(Some(Ok(line))) => {
                    if let Err(error) = handle_line(&process, &line, &scrubber, &router) {
                        eprintln!("hutch coding: {error}");
                    }
                }
                Err(error) => {
                    eprintln!("hutch coding: engine stdout read failed: {error}");
                    break;
                }
            }
        }
        let reason = "engine process exited".to_string();
        process.alive.store(false, Ordering::SeqCst);
        process.fail_pending(&reason);
        let sessions: Vec<String> = lock(&process.subscribers).keys().cloned().collect();
        for session in sessions {
            process.deliver(
                &session,
                ProcessEvent::Closed {
                    reason: reason.clone(),
                },
            );
        }
    })
}

fn handle_line(
    process: &Arc<Process>,
    line: &str,
    scrubber: &Arc<SecretScrubber>,
    router: &RequestRouter,
) -> Result<(), CodingError> {
    let parsed = match protocol::parse_incoming(line) {
        Ok(incoming) => incoming,
        Err(error) => {
            let raw = Json::object(vec![("unparseable_acp_line", Json::string(line))]);
            process.trace_line("in", &scrubber.scrub_message(&raw));
            return Err(CodingError::backend(format!("malformed ACP line: {error}")));
        }
    };
    let raw_value = crate::json::parse(line)
        .map(|value| scrubber.scrub_message(&value))
        .map_err(|error| CodingError::backend(error.to_string()))?;
    process.trace_line("in", &raw_value);
    let incoming = match parsed {
        Incoming::Response { id, result, error } => Incoming::Response {
            id,
            result: result.map(|value| scrubber.scrub_message(&value)),
            error: error.map(|value| scrubber.scrub_message(&value)),
        },
        Incoming::Request { id, method, params } => Incoming::Request {
            id,
            method,
            params: scrubber.scrub_message(&params),
        },
        Incoming::Notification { method, params } => Incoming::Notification {
            method,
            params: scrubber.scrub_message(&params),
        },
        Incoming::Other => Incoming::Other,
    };
    dispatch(process, incoming, router);
    Ok(())
}

fn dispatch(process: &Arc<Process>, incoming: Incoming, router: &RequestRouter) {
    match incoming {
        Incoming::Response { id, result, error } => {
            let Some(id) = id.as_u64() else {
                return;
            };
            let Some(sender) = lock(&process.pending).remove(&id) else {
                return;
            };
            let outcome = match error {
                Some(error) => Err(protocol::error_text(&error)),
                None => Ok(result.unwrap_or(Json::Null)),
            };
            let _ = sender.send(outcome);
        }
        Incoming::Request { id, method, params } => {
            let handler = Arc::clone(router);
            let process = Arc::clone(process);
            thread::spawn(move || handler(process, id, method, params));
        }
        Incoming::Notification { method, params } => {
            if method == "session/update"
                && let Some(session_id) = protocol::session_id_from(&params).map(str::to_string)
            {
                process.deliver(&session_id, ProcessEvent::Notification { params });
            }
        }
        Incoming::Other => {}
    }
}

fn read_bounded_line(
    reader: &mut BufReader<std::process::ChildStdout>,
) -> std::io::Result<Option<Result<String, ()>>> {
    let mut bytes = Vec::new();
    let mut oversized = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(if bytes.is_empty() && !oversized {
                None
            } else if oversized {
                Some(Err(()))
            } else {
                Some(Ok(String::from_utf8_lossy(&bytes).to_string()))
            });
        }
        if let Some(position) = available.iter().position(|byte| *byte == b'\n') {
            let take = position + 1;
            if !oversized {
                if bytes.len() + take > MAX_LINE_BYTES {
                    oversized = true;
                } else {
                    bytes.extend_from_slice(&available[..take]);
                }
            }
            reader.consume(take);
            if oversized {
                return Ok(Some(Err(())));
            }
            let text = String::from_utf8_lossy(&bytes);
            return Ok(Some(Ok(text.trim_end_matches(['\r', '\n']).to_string())));
        }
        let take = available.len();
        if !oversized {
            if bytes.len() + take > MAX_LINE_BYTES {
                oversized = true;
                bytes.clear();
            } else {
                bytes.extend_from_slice(available);
            }
        }
        reader.consume(take);
    }
}

impl Process {
    pub fn shutdown(&self, grace: Duration) {
        self.alive.store(false, Ordering::SeqCst);
        lock(&self.stdin).take();
        if !self.wait_gone(grace) {
            self.kill();
        }
        if let Some(handle) = lock(&self.reader).take() {
            let _ = handle.join();
        }
        if let Some(handle) = lock(&self.stderr).take() {
            let _ = handle.join();
        }
    }

    fn wait_gone(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let mut child = lock(&self.child);
                if child.try_wait().ok().flatten().is_some() {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn kill(&self) {
        let mut child = lock(&self.child);
        if let Ok(None) = child.try_wait() {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        lock(&self.stdin).take();
        self.kill();
    }
}
