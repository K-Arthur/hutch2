//! Local Telegram Bot API protocol server and approval harness for tests.
//!
//! The test runs the real daemon channel worker, real policy queue and real
//! ACP supervisor against this loopback Bot API implementation. It is an
//! automated protocol fixture, not a live Telegram integration.

mod script;
mod server;

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Pin, Supervisor, SupervisorConfig, paths};

use crate::support::{TestDir, config, pin_for, write_agent_with_tools, write_fake, write_policy};
use script::SCRIPT;
pub use server::TelegramServer;

pub const CHANNEL_TOKEN: &str = "approval-test-token-0123456789";
pub const PAIRED_USER: i64 = 111111;
pub const PAIRED_CHAT: i64 = 5001;

pub struct Harness {
    pub dir: TestDir,
    pub app_data: PathBuf,
    binary: PathBuf,
    pin: Pin,
    channel: Option<Channel>,
    pub port: u16,
    pub telegram: TelegramServer,
}

impl Harness {
    pub fn new(name: &str, ttl: u32) -> Self {
        Self::with_agents(name, ttl, &[])
    }

    pub fn with_agents(name: &str, ttl: u32, agents: &[&str]) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = dir.path().join("workspace");
        write_policy(&app_data, &workspace, ttl);
        for agent in agents {
            write_agent_with_tools(&app_data, agent, &workspace, &["file_write"]);
        }
        let telegram = TelegramServer::start();
        write_telegram_config(&app_data, &telegram.base_url());
        write_credential(&app_data);
        let binary = write_fake(dir.path(), "acp", SCRIPT);
        let pin = pin_for(&binary, "0.9.1", name);
        let mut supervisor = Supervisor::new(settings(&dir, &binary, &pin)).expect("supervisor");
        supervisor.start().expect("start");
        let channel = Channel::start(supervisor, channel_config()).expect("channel");
        let port = channel.port();
        Self {
            dir,
            app_data,
            binary,
            pin,
            channel: Some(channel),
            port,
            telegram,
        }
    }

    pub fn restart(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
        let mut supervisor =
            Supervisor::new(settings(&self.dir, &self.binary, &self.pin)).expect("supervisor");
        supervisor.start().expect("start");
        let channel = Channel::start(supervisor, channel_config()).expect("channel");
        self.port = channel.port();
        self.channel = Some(channel);
    }

    pub fn open_store(&self) -> Store {
        Store::open(paths::transcript_path(&self.app_data)).expect("open store")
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

fn settings(dir: &TestDir, binary: &Path, pin: &Pin) -> SupervisorConfig {
    config(
        dir.app_data(),
        Some(binary.to_path_buf()),
        pin.clone(),
        Duration::from_secs(2),
    )
}

fn channel_config() -> ChannelConfig {
    ChannelConfig {
        port: 0,
        token: CHANNEL_TOKEN.to_string(),
        provider: "test".to_string(),
        model: "fake".to_string(),
    }
}

fn write_telegram_config(app_data: &Path, base_url: &str) {
    let directory = app_data.join("channels");
    std::fs::create_dir_all(&directory).expect("channels dir");
    let document = Json::object(vec![
        ("version", Json::from(2)),
        (
            "telegram",
            Json::object(vec![
                ("enabled", Json::from(true)),
                ("api_base_url", Json::string(base_url)),
                (
                    "credential_ref",
                    Json::string("keychain:hutch/telegram/bot-token"),
                ),
                ("paired_user_id", Json::string(PAIRED_USER.to_string())),
                ("chat_id", Json::string(PAIRED_CHAT.to_string())),
                ("approval_alerts", Json::from(true)),
                ("poll_timeout_secs", Json::from(0)),
            ]),
        ),
    ]);
    std::fs::write(directory.join("config.json"), format!("{document}\n")).expect("config");
}

fn write_credential(app_data: &Path) {
    let directory = app_data.join("secrets");
    std::fs::create_dir_all(&directory).expect("secrets dir");
    let document = Json::object(vec![(
        "hutch/telegram/bot-token",
        Json::string("fixture-telegram-token"),
    )]);
    std::fs::write(directory.join("credentials.json"), document.to_string()).expect("credentials");
}

pub fn wait_until<F: FnMut() -> bool>(timeout: Duration, mut predicate: F) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    predicate()
}
