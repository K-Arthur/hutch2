use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Pin, Supervisor};

use crate::support::{self, TestDir};

pub const TOKEN: &str = "scheduler-test-token-0123456789";

pub struct Harness {
    _dir: TestDir,
    app_data: PathBuf,
    binary: PathBuf,
    pin: Pin,
    channel: Option<Channel>,
    keys: std::sync::atomic::AtomicUsize,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str, script: &str, ttl: u32) -> Self {
        let dir = TestDir::new(name);
        support::write_policy(&dir.app_data(), &dir.app_data().join("workspace"), ttl);
        let binary = support::write_fake(dir.path(), "acp", script);
        let pin = support::pin_for(&binary, "0.9.2", name);
        let channel = open_channel(&dir.app_data(), &binary, &pin);
        let port = channel.port();
        Self {
            app_data: dir.app_data(),
            _dir: dir,
            binary,
            pin,
            channel: Some(channel),
            keys: std::sync::atomic::AtomicUsize::new(0),
            port,
        }
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn open_store(&self) -> std::sync::Arc<Store> {
        self.channel
            .as_ref()
            .expect("channel open")
            .store()
            .expect("open store")
    }

    pub fn tick(&self, now: &str) -> Json {
        self.channel
            .as_ref()
            .expect("channel open")
            .scheduler_tick(now)
            .expect("scheduler tick")
    }

    pub fn write_bot(&self, id: &str, schedule: Json, triggers: Vec<Json>, job: &str) {
        let directory = self.app_data.join("bots");
        std::fs::create_dir_all(&directory).expect("bots dir");
        let config = Json::object(vec![
            ("schema_version", Json::string("1.0.0")),
            ("id", Json::string(id)),
            ("name", Json::string(format!("Bot {id}"))),
            ("face", Json::string("resident-test")),
            ("job_description", Json::string(job)),
            ("persona", Json::string("TEST-PERSONA")),
            ("tools", Json::Array(vec![Json::string("shell")])),
            ("workspace", Json::string("workspace")),
            ("schedule", schedule),
            ("triggers", Json::Array(triggers)),
            (
                "memory",
                Json::object(vec![("shared_with", Json::Array(vec![]))]),
            ),
        ]);
        std::fs::write(directory.join(format!("{id}.json")), config.to_string())
            .expect("write bot config");
    }

    pub fn restart(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
        let channel = open_channel(&self.app_data, &self.binary, &self.pin);
        self.port = channel.port();
        self.channel = Some(channel);
    }

    pub fn get(&self, path: &str) -> (u16, String) {
        call(self.port, "GET", path, None, "")
    }

    /// Raw GET for binary routes such as a computer approval picture.
    pub fn get_raw(&self, path: &str) -> (u16, String, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).expect("write");
        let mut response = Vec::new();
        stream.read_to_end(&mut response).expect("read");
        let split = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("header end");
        let head = String::from_utf8_lossy(&response[..split]);
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status");
        let content_type = head
            .lines()
            .skip(1)
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.trim()
                    .eq_ignore_ascii_case("content-type")
                    .then(|| value.trim().to_string())
            })
            .unwrap_or_default();
        (status, content_type, response[split + 4..].to_vec())
    }

    pub fn post(&self, path: &str, key: Option<&str>, body: &str) -> (u16, String) {
        call(self.port, "POST", path, key, body)
    }

    pub fn send(&self, method: &str, path: &str, key: Option<&str>, body: &str) -> (u16, String) {
        call(self.port, method, path, key, body)
    }

    /// Pauses or resumes an assistant through the public route.
    pub fn set_paused(&self, bot_id: &str, paused: bool) {
        let key = format!("pause-{bot_id}-{paused}-{}", self.next_key());
        let (status, body) = call(
            self.port,
            "PATCH",
            &format!("/v1/bots/{bot_id}"),
            Some(&key),
            &format!(r#"{{"paused":{paused}}}"#),
        );
        assert_eq!(status, 200, "pause {bot_id}: {body}");
    }

    fn next_key(&self) -> usize {
        self.keys.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    }

    pub fn email(&self, sender: &str, subject: &str, message_id: &str, now: &str) -> Json {
        self.channel
            .as_ref()
            .expect("channel open")
            .scheduler_email(sender, subject, message_id, now)
            .expect("email trigger")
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

fn open_channel(app_data: &Path, binary: &Path, pin: &Pin) -> Channel {
    let settings = support::config(
        app_data.to_path_buf(),
        Some(binary.to_path_buf()),
        pin.clone(),
        Duration::from_secs(2),
    );
    let mut supervisor = Supervisor::new(settings).expect("supervisor");
    supervisor.start().expect("start");
    Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: TOKEN.to_string(),
            provider: "test".to_string(),
            model: "fake".to_string(),
        },
    )
    .expect("channel")
}

pub fn call_port(
    port: u16,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: &str,
) -> (u16, String) {
    call(port, method, path, key, body)
}

fn call(port: u16, method: &str, path: &str, key: Option<&str>, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let key = key
        .map(|key| format!("Idempotency-Key: {key}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\n{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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

pub fn response_json(body: &str) -> Json {
    json::parse(body).expect("json")
}

pub fn cron_schedule(expression: &str, timezone: &str) -> Json {
    Json::object(vec![
        ("kind", Json::string("cron")),
        ("expression", Json::string(expression)),
        ("timezone", Json::string(timezone)),
    ])
}

pub fn manual_schedule() -> Json {
    Json::object(vec![("kind", Json::string("manual"))])
}
