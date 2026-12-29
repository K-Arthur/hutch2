//! Loopback ComfyUI-protocol test server and helpers for media_generation tests.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::media::{Harness, call, get_json};
use hutch_daemon::json::Json;

pub fn fake_png(width: u32, height: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&[8, 2, 0, 0, 0]);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out
}

pub struct ComfyStub {
    pub port: u16,
    pub requests: Arc<Mutex<Vec<String>>>,
    pub polls: Arc<AtomicUsize>,
    pub mode: Arc<Mutex<StubMode>>,
}

#[derive(Clone)]
pub enum StubMode {
    Image(Vec<u8>),
    Slow,
}

impl ComfyStub {
    pub fn start(mode: StubMode) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind stub");
        let port = listener.local_addr().expect("addr").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let polls = Arc::new(AtomicUsize::new(0));
        let mode = Arc::new(Mutex::new(mode));
        let requests_clone = Arc::clone(&requests);
        let polls_clone = Arc::clone(&polls);
        let mode_clone = Arc::clone(&mode);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                handle_stub(stream, &requests_clone, &polls_clone, &mode_clone);
            }
        });
        Self {
            port,
            requests,
            polls,
            mode,
        }
    }

    pub fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

pub fn handle_stub(
    mut stream: TcpStream,
    requests: &Arc<Mutex<Vec<String>>>,
    polls: &Arc<AtomicUsize>,
    mode: &Arc<Mutex<StubMode>>,
) {
    let Some((method, path, body)) = read_request(&mut stream) else {
        return;
    };
    requests
        .lock()
        .expect("requests")
        .push(format!("{method} {path}"));
    let payload = match path.as_str() {
        "/prompt" => {
            let _ = body;
            br#"{"prompt_id":"p1","number":1,"node_errors":{}}"#.to_vec()
        }
        "/history/p1" => {
            polls.fetch_add(1, Ordering::SeqCst);
            match mode.lock().expect("mode").clone() {
                StubMode::Slow => b"{}".to_vec(),
                StubMode::Image(_) => {
                    br#"{"p1":{"status":{"completed":true,"status_str":"success"},"outputs":{"9":{"images":[{"filename":"out.png","subfolder":"","type":"output"}]}}}}"#.to_vec()
                }
            }
        }
        "/system_stats" => br#"{"system":{"comfyui_version":"0.3.0"}}"#.to_vec(),
        "/object_info" => br#"{"SaveImage":{},"KSampler":{},"LoadImage":{}}"#.to_vec(),
        "/interrupt" | "/queue" => b"{}".to_vec(),
        other if other.starts_with("/view") => match mode.lock().expect("mode").clone() {
            StubMode::Image(bytes) => bytes,
            StubMode::Slow => Vec::new(),
        },
        _ => b"{}".to_vec(),
    };
    let status = 200u16;
    let head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&payload);
}

pub fn read_request(stream: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let mut header_end = None;
    loop {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(pos) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            header_end = Some(pos + 4);
            break;
        }
        if buffer.len() > 64 * 1024 {
            return None;
        }
    }
    let end = header_end?;
    let head = String::from_utf8_lossy(&buffer[..end]);
    let first = head.lines().next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let content_length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    let mut body = buffer[end..].to_vec();
    while body.len() < content_length {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(content_length);
    Some((method, path, body))
}

pub fn configure_comfy(harness: &Harness, endpoint: &str) {
    let dir = harness.app_data.join("media").join("providers");
    std::fs::create_dir_all(&dir).expect("provider dir");
    std::fs::write(
        dir.join("endpoints.json"),
        format!("{{\"comfyui\":\"{endpoint}\"}}\n"),
    )
    .expect("endpoints");
    std::fs::write(
        dir.join("verification.json"),
        "{\"schema_version\":\"1.0.0\",\"entries\":[{\"provider\":\"comfyui\",\"account_id\":\"local\",\"method\":\"probe\",\"verified_at\":\"2026-12-29T00:00:00Z\",\"detail\":{\"nodes\":4}}]}\n",
    )
    .expect("verification");
}

pub fn workflow_json() -> &'static str {
    r#"{"1":{"class_type":"SaveImage","inputs":{"filename_prefix":"hutch"}}}"#
}

pub fn job_state(port: u16, job_id: &str) -> Json {
    let (status, value) = get_json(port, &format!("/v1/media/generation/jobs/{job_id}"));
    assert_eq!(status, 200, "{value}");
    value
}

pub fn wait_terminal(port: u16, job_id: &str) -> Json {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let job = job_state(port, job_id);
        let state = job.get("state").and_then(Json::as_str).unwrap_or("");
        if matches!(state, "completed" | "failed" | "cancelled") {
            return job;
        }
        assert!(Instant::now() < deadline, "job did not finish: {job}");
        thread::sleep(Duration::from_millis(100));
    }
}

pub fn submit(harness: &Harness, workflow: &str, key: Option<&str>) -> (u16, Json) {
    let body = format!(
        "{{\"provider\":\"comfyui\",\"operation\":\"image_generate\",\"prompt\":\"a red square\",\"workflow\":{workflow}}}"
    );
    let headers = key
        .map(|key| vec![("Idempotency-Key", key)])
        .unwrap_or_default();
    let (status, raw) = call(
        harness.port,
        "POST",
        "/v1/media/generation",
        &headers,
        Some(&body),
    );
    (
        status,
        hutch_daemon::json::parse(&raw).unwrap_or(Json::Null),
    )
}
