use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::Supervisor;

use crate::support::{FAKE_ACP, TestDir, config, pin_for, write_fake};

pub const TOKEN: &str = "setup-test-token-0123456789";

pub struct Harness {
    dir: TestDir,
    app_data: PathBuf,
    channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        std::fs::create_dir_all(&app_data).expect("app data");
        let fake = write_fake(dir.path(), "acp", FAKE_ACP);
        let pin = pin_for(&fake, "0.9.1", name);
        let mut supervisor = Supervisor::new(config(
            app_data.clone(),
            Some(fake),
            pin,
            Duration::from_secs(2),
        ))
        .expect("supervisor");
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

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn workspace(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::create_dir_all(&path).expect("workspace");
        std::fs::canonicalize(path).expect("canonical workspace")
    }

    pub fn call(&self, method: &str, path: &str, token: Option<&str>, body: &str) -> (u16, String) {
        self.request(method, path, token, &[], body)
    }

    pub fn call_with_headers(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        extra: &[(&str, &str)],
        body: &str,
    ) -> (u16, String) {
        self.request(method, path, token, extra, body)
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        extra: &[(&str, &str)],
        body: &str,
    ) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .expect("timeout");
        let auth = token
            .map(|token| format!("Authorization: Bearer {token}\r\n"))
            .unwrap_or_default();
        let extra = extra
            .iter()
            .map(|(name, value)| format!("{name}: {value}\r\n"))
            .collect::<String>();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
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

    pub fn get(&self, path: &str) -> Json {
        let (status, body) = self.call("GET", path, Some(TOKEN), "");
        assert_eq!(status, 200, "{path}: {body}");
        json::parse(&body).expect("json")
    }

    pub fn post(&self, path: &str, body: Json) -> (u16, Json) {
        let (status, text) = self.call("POST", path, Some(TOKEN), &body.to_string());
        let value = json::parse(&text).unwrap_or_else(|_| Json::string(text));
        (status, value)
    }

    pub fn post_ok(&self, path: &str, body: Json) -> Json {
        let (status, value) = self.post(path, body);
        assert_eq!(status, 200, "{path}: {value}");
        value
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
    }
}

pub struct MockServer {
    pub base: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockServer {
    pub fn start(handler: impl Fn(&str, &str, &str) -> (u16, String) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = serve_connection(stream, &handler);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}/v1"),
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve_connection(
    mut stream: TcpStream,
    handler: &impl Fn(&str, &str, &str) -> (u16, String),
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = find(&buffer, b"\r\n\r\n") {
            break position;
        }
        if buffer.len() > 64 * 1024 {
            return Ok(());
        }
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = head.lines();
    let mut request_line = lines.next().unwrap_or("").split_whitespace();
    let method = request_line.next().unwrap_or("").to_string();
    let path = request_line.next().unwrap_or("").to_string();
    let length = lines
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    let body_start = header_end + 4;
    while buffer.len() < body_start + length {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let body_end = (body_start + length).min(buffer.len());
    let body = String::from_utf8_lossy(&buffer[body_start..body_end]).to_string();
    let (status, response_body) = handler(&method, &path, &body);
    let response = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
        response_body.len()
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

fn find(buffer: &[u8], needle: &[u8]) -> Option<usize> {
    buffer
        .windows(needle.len())
        .position(|window| window == needle)
}

pub fn closed_base() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    format!("http://127.0.0.1:{port}/v1")
}

pub const OLLAMA_MODELS: &str = r#"[{"name":"tiny:latest","details":{"context_length":4096}}]"#;

pub fn ollama_server(models: &'static str) -> MockServer {
    MockServer::start(move |method, path, _body| {
        if method == "GET" && path == "/api/tags" {
            (200, format!(r#"{{"models":{models}}}"#))
        } else if method == "POST" && path == "/v1/chat/completions" {
            (
                200,
                r#"{"id":"cmpl-1","model":"tiny:latest","choices":[{"message":{"role":"assistant","content":"OK"}}],"usage":{"prompt_tokens":10,"completion_tokens":1}}"#
                    .to_string(),
            )
        } else {
            (404, r#"{"error":"not found"}"#.to_string())
        }
    })
}

pub fn read_json(path: &Path) -> Json {
    json::parse(&std::fs::read_to_string(path).expect("read json")).expect("parse json")
}

pub fn connect_local(harness: &Harness, base: &str, model: Option<&str>) -> (u16, Json) {
    let mut entries = vec![
        ("provider", Json::string("ollama")),
        ("api_base", Json::string(base)),
    ];
    if let Some(model) = model {
        entries.push(("model", Json::string(model)));
    }
    harness.post("/v1/setup/provider/local", Json::object(entries))
}
