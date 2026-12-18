use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::model::{DecisionIntent, OutboxItem, OutboxPayload, SendResult};
use super::store_path;

static COUNTER: AtomicU64 = AtomicU64::new(1);

pub(super) fn temp_dir() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("hutch-outbox-{}-{id}", std::process::id()))
}

pub(super) fn intent(approval_id: &str, decision: &str) -> DecisionIntent {
    DecisionIntent {
        approval_id: approval_id.to_string(),
        decision: decision.to_string(),
        standing_action_class: None,
        standing_scope_kind: None,
        standing_scope_value: None,
        standing_expires_at: None,
        standing_max_uses: None,
    }
}

pub(super) struct MockState {
    pub(super) online: AtomicBool,
    pub(super) drop_response_once: AtomicBool,
    pub(super) keys: Mutex<Vec<String>>,
    pub(super) applied: Mutex<HashSet<String>>,
}

pub(super) struct MockServer {
    pub(super) base: String,
    pub(super) state: Arc<MockState>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    pub(super) fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("listener");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("addr").port();
        let state = Arc::new(MockState {
            online: AtomicBool::new(false),
            drop_response_once: AtomicBool::new(false),
            keys: Mutex::new(Vec::new()),
            applied: Mutex::new(HashSet::new()),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !thread_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut socket, _)) => handle_connection(&mut socket, &thread_state),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            state,
            stop,
            handle: Some(handle),
        }
    }

    pub(super) fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn handle_connection(socket: &mut TcpStream, state: &MockState) {
    let request = match read_request(socket) {
        Some(request) => request,
        None => return,
    };
    if !state.online.load(Ordering::SeqCst) {
        return;
    }
    let key = header_value(&request, "idempotency-key").unwrap_or_default();
    state.keys.lock().expect("keys").push(key.clone());
    let body = r#"{"id":"hutch-approval-1","state":"approved","decision":"approve_once","decided_by":"phone"}"#;
    if state.drop_response_once.swap(false, Ordering::SeqCst) {
        // Simulate a lost acknowledgement after the daemon applied the decision.
        state.applied.lock().expect("applied").insert(key);
        return;
    }
    state.applied.lock().expect("applied").insert(key);
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = socket.write_all(response.as_bytes());
}

fn read_request(socket: &mut TcpStream) -> Option<String> {
    socket
        .set_read_timeout(Some(Duration::from_millis(500)))
        .ok()?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = socket.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(split) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buffer[..split]).to_string();
            let length = header_value(&head, "content-length")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            if buffer.len() >= split + 4 + length {
                return Some(String::from_utf8_lossy(&buffer).to_string());
            }
        }
    }
}

fn header_value(request: &str, name: &str) -> Option<String> {
    request.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

pub(super) fn http_decision(base: &str, dir: &Path, item: &OutboxItem) -> SendResult {
    let on_disk: Value = serde_json::from_str(
        &fs::read_to_string(store_path(dir)).expect("outbox exists before send"),
    )
    .expect("outbox json");
    assert_eq!(
        on_disk["pending"][0]["idempotency_key"],
        item.idempotency_key
    );
    let approval_id = match &item.payload {
        OutboxPayload::Decision { approval_id, .. } => approval_id.as_str(),
        _ => "unknown",
    };
    let path = format!("/v1/approvals/{approval_id}/decision");
    let headers = [("Idempotency-Key", item.idempotency_key.as_str())];
    match crate::daemon_client::request(
        base,
        "POST",
        &path,
        "token",
        &headers,
        Some(&serde_json::json!({"decision": "approve_once"})),
    ) {
        Ok(response) if response.status == 200 => SendResult::Delivered(response.body),
        Ok(response) => SendResult::Refused {
            status: response.status,
            code: "refused".to_string(),
            message: "refused".to_string(),
        },
        Err(reason) => SendResult::Retry { reason },
    }
}

pub(super) fn enqueue_three_commands(dir: &Path) -> (OutboxItem, OutboxItem, OutboxItem) {
    let first = super::enqueue_command(
        dir,
        OutboxPayload::Send {
            bot_id: "default".into(),
            prompt: "first".into(),
        },
    )
    .expect("first");
    let second = super::enqueue_command(
        dir,
        OutboxPayload::Send {
            bot_id: "default".into(),
            prompt: "second".into(),
        },
    )
    .expect("second");
    let third = super::enqueue_command(
        dir,
        OutboxPayload::Cancel {
            run_id: "run-1".into(),
        },
    )
    .expect("third");
    (first, second, third)
}
