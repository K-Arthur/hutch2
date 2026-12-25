//! Minimal SSE MCP reader: background GET stream parsing `endpoint` and JSON
//! `data:` events. Loopback HTTP uses a raw socket with short read timeouts so
//! shutdown is prompt; HTTPS falls back to the existing streaming transport.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::json::{self, Json};
use crate::provider::http::{HttpRequest, HttpTransport, SystemHttp};

use super::logs::LogBuffer;

pub(super) enum SseEvent {
    Endpoint(String),
    Message(Json),
    Closed(String),
}

pub(super) struct SseReader {
    base_url: String,
    endpoint: Option<String>,
    pending: VecDeque<Json>,
    receiver: Receiver<SseEvent>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    logs: Arc<LogBuffer>,
    raw_http: bool,
}

impl SseReader {
    pub(super) fn start(url: String, headers: Vec<(String, String)>, logs: Arc<LogBuffer>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let raw_http = url.starts_with("http://");
        let thread = {
            let url = url.clone();
            let stop = Arc::clone(&stop);
            let logs = Arc::clone(&logs);
            Some(std::thread::spawn(move || {
                if raw_http {
                    raw_sse_loop(&url, &headers, &logs, &sender, &stop);
                } else {
                    https_sse_loop(&url, &headers, &logs, &sender, &stop);
                }
                let _ = sender.send(SseEvent::Closed("SSE stream closed".to_string()));
            }))
        };
        Self {
            base_url: url,
            endpoint: None,
            pending: VecDeque::new(),
            receiver,
            stop,
            thread,
            logs,
            raw_http,
        }
    }

    pub(super) fn wait_endpoint(&mut self, timeout: Duration) -> Result<String, String> {
        if let Some(endpoint) = &self.endpoint {
            return Ok(endpoint.clone());
        }
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("SSE endpoint event timed out".to_string());
            }
            match self.receiver.recv_timeout(remaining) {
                Ok(SseEvent::Endpoint(value)) => {
                    let resolved = resolve_endpoint(&self.base_url, &value);
                    self.endpoint = Some(resolved.clone());
                    return Ok(resolved);
                }
                Ok(SseEvent::Message(message)) => self.pending.push_back(message),
                Ok(SseEvent::Closed(reason)) => return Err(reason),
                Err(RecvTimeoutError::Timeout) => {
                    return Err("SSE endpoint event timed out".to_string());
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("SSE stream disconnected".to_string());
                }
            }
        }
    }

    pub(super) fn response(&mut self, expected_id: i64, timeout: Duration) -> Result<Json, String> {
        let deadline = Instant::now() + timeout;
        if let Some(index) = self
            .pending
            .iter()
            .position(|message| matches_id(message, expected_id))
        {
            return Ok(self.pending.remove(index).unwrap_or(Json::Null));
        }
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("SSE response timed out".to_string());
            }
            match self.receiver.recv_timeout(remaining) {
                Ok(SseEvent::Message(message)) => {
                    if matches_id(&message, expected_id) {
                        return Ok(message);
                    }
                    if message.get("method").is_some() {
                        self.logs.push(&format!(
                            "[mcp] SSE server request ignored: {}",
                            message
                                .get("method")
                                .and_then(Json::as_str)
                                .unwrap_or("unknown")
                        ));
                    }
                }
                Ok(SseEvent::Endpoint(value)) => {
                    self.endpoint = Some(resolve_endpoint(&self.base_url, &value));
                }
                Ok(SseEvent::Closed(reason)) => {
                    return Err(self.logs.redact(&reason));
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err("SSE response timed out".to_string());
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("SSE stream disconnected".to_string());
                }
            }
        }
    }

    pub(super) fn endpoint_or_base(&mut self, timeout: Duration) -> String {
        match self.wait_endpoint(timeout) {
            Ok(endpoint) => endpoint,
            Err(_) => self.base_url.clone(),
        }
    }
}

impl Drop for SseReader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if self.raw_http
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

fn matches_id(message: &Json, expected_id: i64) -> bool {
    message.get("id").and_then(Json::as_i64) == Some(expected_id)
}

fn resolve_endpoint(base: &str, endpoint: &str) -> String {
    if endpoint.starts_with("http://") || endpoint.starts_with("https://") {
        return endpoint.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("http", base));
    let authority = rest.split('/').next().unwrap_or(rest);
    if endpoint.starts_with('/') {
        format!("{scheme}://{authority}{endpoint}")
    } else {
        let base_dir = match rest.rfind('/') {
            Some(index) => &rest[..=index],
            None => "/",
        };
        format!("{scheme}://{authority}{base_dir}{endpoint}")
    }
}

fn raw_sse_loop(
    url: &str,
    headers: &[(String, String)],
    logs: &Arc<LogBuffer>,
    sender: &mpsc::Sender<SseEvent>,
    stop: &Arc<AtomicBool>,
) {
    let Some(mut stream) = open_sse_stream(url, headers, logs) else {
        return;
    };
    pump_sse(&mut stream, logs, sender, stop);
}

fn open_sse_stream(
    url: &str,
    headers: &[(String, String)],
    logs: &Arc<LogBuffer>,
) -> Option<TcpStream> {
    let parsed = match parse_http_url(url) {
        Ok(parsed) => parsed,
        Err(error) => {
            logs.push(&format!("[mcp] SSE url: {error}"));
            return None;
        }
    };
    let address = format!("{}:{}", parsed.host, parsed.port);
    let Ok(socket) = address
        .to_socket_addrs()
        .ok()
        .and_then(|mut it| it.next())
        .ok_or(())
    else {
        logs.push("[mcp] SSE host did not resolve");
        return None;
    };
    let mut stream = match TcpStream::connect_timeout(&socket, Duration::from_secs(5)) {
        Ok(stream) => stream,
        Err(error) => {
            logs.push(&format!("[mcp] SSE connect failed: {error}"));
            return None;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let mut request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nAccept: text/event-stream\r\nConnection: close\r\n",
        parsed.path, parsed.host
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return None;
    }
    Some(stream)
}

fn pump_sse(
    stream: &mut TcpStream,
    logs: &Arc<LogBuffer>,
    sender: &mpsc::Sender<SseEvent>,
    stop: &Arc<AtomicBool>,
) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut header_done = false;
    let mut pending = String::new();
    let mut state = SseState::default();
    while !stop.load(Ordering::SeqCst) {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }
        if !header_done {
            let Some(index) = find_bytes(&buffer, b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&buffer[..index]).to_string();
            let status = head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("");
            if status != "200" {
                logs.push(&format!("[mcp] SSE GET returned HTTP {status}"));
                return;
            }
            buffer.drain(..index + 4);
            header_done = true;
        }
        pending.push_str(&String::from_utf8_lossy(&buffer));
        buffer.clear();
        while let Some(index) = pending.find('\n') {
            let line = pending[..index].trim_end_matches('\r').to_string();
            pending.drain(..=index);
            dispatch_sse_line(&line, &mut state, logs, sender);
        }
    }
}

#[derive(Default)]
struct SseState {
    event: Option<String>,
    data: String,
}

fn dispatch_sse_line(
    line: &str,
    state: &mut SseState,
    logs: &Arc<LogBuffer>,
    sender: &mpsc::Sender<SseEvent>,
) {
    if line.starts_with(':') {
        return;
    }
    if line.is_empty() {
        if !state.data.is_empty() {
            let data = std::mem::take(&mut state.data);
            let event = state.event.take().unwrap_or_default();
            if event == "endpoint" {
                let _ = sender.send(SseEvent::Endpoint(data));
            } else if let Ok(message) = json::parse(data.trim()) {
                let _ = sender.send(SseEvent::Message(message));
            } else {
                logs.push("[mcp] SSE data event was not JSON");
            }
        }
        state.event = None;
        return;
    }
    if let Some(value) = line.strip_prefix("event:") {
        state.event = Some(value.trim().to_string());
    } else if let Some(value) = line.strip_prefix("data:") {
        if !state.data.is_empty() {
            state.data.push('\n');
        }
        state.data.push_str(value.trim_start());
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

struct ParsedUrl {
    host: String,
    port: u16,
    path: String,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "raw SSE supports http:// loopback only".to_string())?;
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|ch| ch.is_ascii_digit()) => (
            host.to_string(),
            port.parse().map_err(|_| "invalid SSE port".to_string())?,
        ),
        _ => (authority.to_string(), 80),
    };
    Ok(ParsedUrl {
        host,
        port,
        path: path.to_string(),
    })
}

fn https_sse_loop(
    url: &str,
    headers: &[(String, String)],
    logs: &Arc<LogBuffer>,
    sender: &mpsc::Sender<SseEvent>,
    stop: &Arc<AtomicBool>,
) {
    let mut request_headers = vec![("Accept".to_string(), "text/event-stream".to_string())];
    request_headers.extend(headers.iter().cloned());
    let request = HttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: request_headers,
        body: None,
    };
    let mut pending = String::new();
    let state = Mutex::new(SseState::default());
    let result = SystemHttp.send_stream(&request, &mut |status, chunk| {
        if let Some(code) = status
            && code != 200
        {
            logs.push(&format!("[mcp] SSE GET returned HTTP {code}"));
        }
        if stop.load(Ordering::SeqCst) {
            return;
        }
        pending.push_str(&String::from_utf8_lossy(chunk));
        while let Some(index) = pending.find('\n') {
            let line = pending[..index].trim_end_matches('\r').to_string();
            pending.drain(..=index);
            let mut guard = state.lock().unwrap_or_else(|p| p.into_inner());
            dispatch_sse_line(&line, &mut guard, logs, sender);
        }
    });
    if let Err(error) = result {
        logs.push(&format!("[mcp] SSE stream failed: {error}"));
    }
}
