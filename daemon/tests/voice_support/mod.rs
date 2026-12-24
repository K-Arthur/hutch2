#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::Supervisor;

use crate::support::{TestDir, config, pin_for, wait_until, write_fake};

pub const TOKEN: &str = "voice-test-token-0123456789";
pub const FAKE_ACP: &str = include_str!("fake_voice_acp.py");
pub const FAKE_HOST: &str = include_str!("fake_voice_host.py");
pub const CATALOG: &str = include_str!("../../../voice/models.lock.json");
pub const TTS_MODEL: &str = "tts-kokoro-int8-multi-lang-v1_1";
pub const ASR_MODEL: &str = "asr-streaming-zipformer-en-2023-06-26";

pub struct Harness {
    pub dir: TestDir,
    pub app_data: PathBuf,
    pub channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str, voice_config: &str, models_installed: bool) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        crate::support::write_policy(&app_data, &dir.path().join("workspace"), 60);
        let acp = write_fake(dir.path(), "acp", FAKE_ACP);
        let pin = pin_for(&acp, "0.9.0", name);
        install_host(&app_data);
        write_config(&app_data, voice_config);
        if models_installed {
            install_model_markers(&app_data);
        }
        let settings = config(app_data.clone(), Some(acp), pin, Duration::from_secs(3));
        let mut supervisor = Supervisor::new(settings).expect("supervisor");
        supervisor.start().expect("start");
        let channel = Channel::start(
            supervisor,
            ChannelConfig {
                port: 0,
                token: TOKEN.to_string(),
                provider: "test".to_string(),
                model: "fake".to_string(),
            },
        )
        .expect("channel");
        let port = channel.port();
        Self {
            dir,
            app_data,
            channel: Some(channel),
            port,
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
        let _ = &self.dir;
    }
}

pub fn install_host(app_data: &Path) {
    let bin_dir = app_data.join("voice").join("bin");
    std::fs::create_dir_all(&bin_dir).expect("bin dir");
    write_fake(&bin_dir, "hutch-voice", FAKE_HOST);
}

pub fn write_config(app_data: &Path, body: &str) {
    let dir = app_data.join("voice");
    std::fs::create_dir_all(&dir).expect("voice dir");
    std::fs::write(dir.join("test_config.json"), body).expect("voice config");
}

pub fn install_model_markers(app_data: &Path) {
    let catalog = json::parse(CATALOG).expect("catalog");
    for entry in catalog
        .get("models")
        .and_then(Json::as_array)
        .expect("models")
    {
        let engine = entry.get("engine").and_then(Json::as_str).expect("engine");
        let id = entry.get("id").and_then(Json::as_str).expect("id");
        let dir = app_data.join("voice/models").join(engine).join(id);
        std::fs::create_dir_all(&dir).expect("model dir");
        std::fs::write(dir.join("installed.json"), "{}").expect("manifest");
    }
}

pub fn call(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(6)))
        .expect("timeout");
    let payload = body.unwrap_or("");
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: {}\r\nConnection: close\r\n",
        payload.len()
    );
    if body.is_some() {
        request.push_str("Content-Type: application/json\r\n");
    }
    for (key, value) in headers {
        request.push_str(&format!("{key}: {value}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(payload);
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .expect("status");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

pub fn get_json(port: u16, path: &str) -> (u16, Json) {
    let (status, body) = call(port, "GET", path, &[], None);
    let parsed = json::parse(&body).unwrap_or(Json::Null);
    (status, parsed)
}

pub fn post_json(port: u16, path: &str, body: &str) -> (u16, String) {
    call(port, "POST", path, &[], Some(body))
}

pub fn snapshot(port: u16, session_id: &str) -> Json {
    let (status, body) = get_json(port, &format!("/v1/voice/sessions/{session_id}"));
    assert_eq!(status, 200, "snapshot: {body}");
    body
}

pub fn wait_state(port: u16, session_id: &str, state: &str, timeout: Duration) -> Json {
    let mut last = Json::Null;
    let matched = wait_until(timeout, || {
        last = snapshot(port, session_id);
        last.get("state").and_then(Json::as_str) == Some(state)
    });
    assert!(matched, "expected state {state}, last snapshot {last}");
    last
}

/// Replays all buffered SSE events for a session or global log.
pub fn read_sse(port: u16, path: &str) -> Vec<(String, Json)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect sse");
    stream
        .set_read_timeout(Some(Duration::from_millis(250)))
        .expect("timeout");
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("write sse");
    let mut raw = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => raw.extend_from_slice(&buffer[..read]),
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&raw);
    let Some((_, rest)) = text.split_once("\r\n\r\n") else {
        return Vec::new();
    };
    rest.split("\n\n")
        .filter_map(|block| {
            let mut name = None;
            let mut data = None;
            for line in block.lines() {
                if let Some(value) = line.strip_prefix("event: ") {
                    name = Some(value.trim().to_string());
                } else if let Some(value) = line.strip_prefix("data: ") {
                    data = Some(json::parse(value.trim()).ok()?);
                }
            }
            Some((name?, data?))
        })
        .collect()
}

pub fn runs(port: u16) -> Json {
    let (status, body) = get_json(port, "/v1/runs?limit=5");
    assert_eq!(status, 200, "runs: {body}");
    body
}
