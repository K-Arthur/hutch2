use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Pin, Supervisor};

use crate::support::{self, TestDir};

pub const TOKEN: &str = "spend-route-test-token-0123456789";

pub struct Harness {
    _dir: TestDir,
    app_data: PathBuf,
    binary: PathBuf,
    pin: Pin,
    channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        let workspace = dir.app_data().join("workspace");
        support::write_policy(&dir.app_data(), &workspace, 60);
        for bot in ["alpha", "beta"] {
            support::write_bot_config(
                &dir.app_data(),
                bot,
                &workspace,
                &["read_file", "write_file", "shell", "http_request"],
            );
        }
        let binary = support::write_fake(dir.path(), "acp", support::STREAM_ACP);
        let pin = support::pin_for(&binary, "0.9.2", name);
        let channel = open_channel(&dir.app_data(), &binary, &pin);
        let port = channel.port();
        Self {
            app_data: dir.app_data(),
            _dir: dir,
            binary,
            pin,
            channel: Some(channel),
            port,
        }
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn open_store(&self) -> Arc<Store> {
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

    pub fn get_ok(&self, path: &str) -> Json {
        let (status, body) = self.get(path);
        assert_eq!(status, 200, "{path}: {body}");
        json::parse(&body).expect("json")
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
