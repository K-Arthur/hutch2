#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::Supervisor;

use crate::support::{TestDir, config, pin_for, write_fake};

pub const TOKEN: &str = "media-test-token-0123456789";
pub const FAKE_HOST: &str = include_str!("fake_media_host.py");

pub struct Harness {
    pub dir: TestDir,
    pub app_data: PathBuf,
    pub workspace: PathBuf,
    pub channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str) -> Self {
        Self::with_config(
            name,
            r#"{"max_jobs":1,"queue_limit":8,"timeout_ms":8000,"no_progress_timeout_ms":8000,"hw":"cpu","stream_copy":"never","relaxed_pin":true}"#,
        )
    }

    pub fn with_config(name: &str, config_body: &str) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        crate::support::write_policy(&app_data, &workspace, 60);
        let bin_dir = app_data.join("media").join("bin");
        std::fs::create_dir_all(&bin_dir).expect("media bin dir");
        write_fake(&bin_dir, "hutch-media", FAKE_HOST);
        write_config(&app_data, config_body);
        write_test_config(&app_data, "{}");
        let acp = write_fake(dir.path(), "acp", crate::support::FAKE_ACP);
        let pin = pin_for(&acp, "0.9.0", name);
        let settings = config(app_data.clone(), Some(acp), pin, Duration::from_secs(2));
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
            workspace,
            channel: Some(channel),
            port,
        }
    }

    pub fn write_file(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = self.workspace.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("parent");
        }
        std::fs::write(&path, bytes).expect("write workspace file");
        path
    }

    pub fn config(&self, body: &str) {
        write_config(&self.app_data, body);
    }

    pub fn test_config(&self, body: &str) {
        write_test_config(&self.app_data, body);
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

pub fn write_config(app_data: &Path, body: &str) {
    let dir = app_data.join("media");
    std::fs::create_dir_all(&dir).expect("media dir");
    std::fs::write(dir.join("config.json"), body).expect("media config");
}

pub fn write_test_config(app_data: &Path, body: &str) {
    let dir = app_data.join("media");
    std::fs::create_dir_all(&dir).expect("media dir");
    std::fs::write(dir.join("test_config.json"), body).expect("test config");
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
        .set_read_timeout(Some(Duration::from_secs(8)))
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
    (status, json::parse(&body).unwrap_or(Json::Null))
}

pub fn post_json(port: u16, path: &str, body: &str) -> (u16, Json) {
    let (status, raw) = call(port, "POST", path, &[], Some(body));
    (status, json::parse(&raw).unwrap_or(Json::Null))
}

pub fn post_with_key(port: u16, path: &str, body: &str, key: &str) -> (u16, Json) {
    let (status, raw) = call(port, "POST", path, &[("Idempotency-Key", key)], Some(body));
    (status, json::parse(&raw).unwrap_or(Json::Null))
}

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

pub fn create_project(harness: &Harness, assets: &[&str]) -> Json {
    let items: Vec<String> = assets
        .iter()
        .map(|path| format!(r#"{{"path":"{path}"}}"#))
        .collect();
    let body = format!(r#"{{"name":"test cut","assets":[{}]}}"#, items.join(","));
    let (status, project) = post_json(harness.port, "/v1/media/projects", &body);
    assert_eq!(status, 201, "create project: {project}");
    project
}

pub fn project_id(project: &Json) -> String {
    project
        .get("project_id")
        .and_then(Json::as_str)
        .expect("project id")
        .to_string()
}

pub fn snapshot(port: u16, job_id: &str) -> Json {
    let (status, value) = get_json(port, &format!("/v1/media/jobs/{job_id}"));
    assert_eq!(status, 200, "job snapshot: {value}");
    value
}

pub fn wait_job(
    port: u16,
    job_id: &str,
    predicate: impl Fn(&Json) -> bool,
    timeout: Duration,
) -> Json {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let value = snapshot(port, job_id);
        if predicate(&value) {
            return value;
        }
        assert!(std::time::Instant::now() < deadline, "job timeout: {value}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn wait_terminal(port: u16, job_id: &str, timeout: Duration) -> Json {
    wait_job(
        port,
        job_id,
        |value| {
            matches!(
                value.get("state").and_then(Json::as_str),
                Some("completed" | "failed" | "cancelled")
            )
        },
        timeout,
    )
}

pub fn array<'a>(value: &'a Json, key: &str) -> &'a [Json] {
    value.get(key).and_then(Json::as_array).unwrap_or(&[])
}

pub fn field_str<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

pub fn field_u64(value: &Json, key: &str) -> u64 {
    value.get(key).and_then(Json::as_u64).unwrap_or(0)
}

pub fn find_named<'a>(items: &'a [Json], name: &str) -> Option<&'a Json> {
    items.iter().find(|item| field_str(item, "name") == name)
}
