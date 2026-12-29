#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::Supervisor;

use crate::support::{self, TestDir, config, pin_for, write_fake};

pub const TOKEN: &str = "conversations-test-token-0123456789";
const FAKE: &str = include_str!("../session_pool_support/fake_sessions.py");

/// A channel over the session fake. `restart` stops the daemon and starts a
/// new one on the same app data, as a quit and relaunch would.
pub struct Harness {
    pub dir: TestDir,
    pub channel: Option<Channel>,
    pub port: u16,
    name: String,
}

impl Harness {
    pub fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        support::write_policy(&dir.app_data(), &dir.path().join("workspace"), 60);
        write_fake(dir.path(), "zeroclaw", FAKE);
        let mut harness = Self {
            dir,
            channel: None,
            port: 0,
            name: name.to_string(),
        };
        harness.launch();
        harness
    }

    fn launch(&mut self) {
        let fake = self.dir.path().join("zeroclaw");
        let pin = pin_for(&fake, "0.9.0", &self.name);
        let settings = config(self.dir.app_data(), Some(fake), pin, Duration::from_secs(3));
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
        self.port = channel.port();
        self.channel = Some(channel);
    }

    pub fn restart(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
        self.launch();
    }

    /// Starts a new daemon on the same app data before the old one is
    /// stopped, as a crash and relaunch would: the old run is still open in
    /// the store when the new supervisor opens it.
    pub fn crash_restart(&mut self) {
        let old = self.channel.take().expect("channel open");
        old.shutdown();
        self.launch();
        old.wait();
    }

    pub fn channel(&self) -> &Channel {
        self.channel.as_ref().expect("channel open")
    }

    pub fn records_unmapped(&self, source: &str) -> Vec<Json> {
        std::fs::read_to_string(self.app_data().join("transcript/events.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| json::parse(line).ok())
            .filter(|record| record.get("source").and_then(Json::as_str) == Some(source))
            .collect()
    }

    pub fn app_data(&self) -> PathBuf {
        self.dir.app_data()
    }

    pub fn call(&self, method: &str, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
        let extra = key
            .map(|key| format!("Idempotency-Key: {key}\r\n"))
            .unwrap_or_default();
        let (status, body) = raw_call(self.port, method, path, &extra, body);
        (status, json::parse(&body).unwrap_or(Json::Null))
    }

    pub fn create_dm(&self, key: &str) -> String {
        let (status, created) = self.call(
            "POST",
            "/v1/conversations",
            Some(key),
            r#"{"kind":"dm","title":"Plans"}"#,
        );
        assert_eq!(status, 201, "{created}");
        text(&created, "id")
    }

    pub fn post(&self, id: &str, key: &str, message: &str) -> (u16, Json) {
        let body = Json::object(vec![("text", Json::string(message))]).to_string();
        self.call(
            "POST",
            &format!("/v1/conversations/{id}/messages"),
            Some(key),
            &body,
        )
    }

    pub fn messages(&self, id: &str) -> Vec<(String, String)> {
        let (status, page) = self.call(
            "GET",
            &format!("/v1/conversations/{id}/messages?limit=200"),
            None,
            "",
        );
        assert_eq!(status, 200, "{page}");
        page.get("items")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        let author = item
                            .get("author")
                            .and_then(|a| a.get("kind"))
                            .and_then(Json::as_str);
                        (author.unwrap_or("").to_string(), text(item, "text"))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Waits until the conversation holds `count` agent messages.
    pub fn wait_replies(&self, id: &str, count: usize) -> Vec<(String, String)> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let messages = self.messages(id);
            let replies = messages
                .iter()
                .filter(|(author, _)| author == "agent")
                .count();
            if replies >= count || Instant::now() > deadline {
                assert!(replies >= count, "waited for {count} replies: {messages:?}");
                return messages;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn records(&self, kind: &str) -> Vec<Json> {
        std::fs::read_to_string(self.app_data().join("transcript/events.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| json::parse(line).ok())
            .filter(|record| record.get("type").and_then(Json::as_str) == Some(kind))
            .collect()
    }

    /// Reads a conversation's event stream until `marker` appears.
    pub fn stream_until(&self, id: &str, after: u64, marker: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .expect("timeout");
        let request = format!(
            "GET /v1/conversations/{id}/events?after={after} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).expect("write");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = String::new();
        let mut buffer = [0u8; 4096];
        while !seen.contains(marker) && Instant::now() < deadline {
            if let Ok(read) = stream.read(&mut buffer) {
                if read == 0 {
                    break;
                }
                seen.push_str(&String::from_utf8_lossy(&buffer[..read]));
            }
        }
        seen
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

pub fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

pub fn raw_call(port: u16, method: &str, path: &str, extra: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
        .map(|(_, body)| body)
        .unwrap_or("");
    (status, body.to_string())
}
