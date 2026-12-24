#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::types::*;
use hutch_daemon::provider::{write_provider_record, write_router_config};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Supervisor, paths};

use crate::base_support::{TestDir, config as base_config, pin_for, write_fake};
use crate::provider_support::{default_rules, model, provider_record, router_config};

pub const TOKEN: &str = "coding-lane-test-token-0123456789";
pub const BOT: &str = "coding-bot";
pub const MODEL: &str = "deepseek/deepseek-v4.1-flash";
pub const CALCULATOR_BUGGY: &str =
    "def add(a, b):\n    return a - b\n\n\ndef multiply(a, b):\n    return a * b\n";
pub const CALCULATOR_FIXED: &str =
    "def add(a, b):\n    return a + b\n\n\ndef multiply(a, b):\n    return a * b\n";
pub const CALCULATOR_TEST: &str = "import unittest\nfrom calculator import add, multiply\n\nclass CalculatorTest(unittest.TestCase):\n    def test_add(self):\n        self.assertEqual(add(2, 3), 5)\n    def test_multiply(self):\n        self.assertEqual(multiply(2, 3), 6)\n\nif __name__ == \"__main__\":\n    unittest.main()\n";

pub struct Harness {
    dir: TestDir,
    pub app_data: PathBuf,
    pub workspace: PathBuf,
    pub port: u16,
    channel: Option<Channel>,
}

impl Harness {
    pub fn new(name: &str, script_template: &str) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        std::fs::write(workspace.join("calculator.py"), CALCULATOR_BUGGY).expect("calculator");
        std::fs::write(workspace.join("test_calculator.py"), CALCULATOR_TEST).expect("test");
        setup_app_files(&app_data, &workspace, "env:UNUSED_CODING_TEST");
        let script = script_template
            .replace(
                "__LOG_PATH__",
                &dir.path().join("fake.log").to_string_lossy(),
            )
            .replace(
                "__TRIGGER_PATH__",
                &dir.path().join("trigger.txt").to_string_lossy(),
            )
            .replace(
                "__OUTSIDE_PATH__",
                &dir.path().join("outside.txt").to_string_lossy(),
            );
        let fake = write_fake(dir.path(), "fake-opencode", &script);
        let pin = pin_for(&fake, "0.9.0", name);
        let mut settings = base_config(
            app_data.clone(),
            Some(fake.clone()),
            pin,
            Duration::from_secs(2),
        );
        settings.coding_binary = Some(fake);
        settings.coding_start_timeout = Duration::from_secs(5);
        settings.coding_turn_timeout = Duration::from_secs(10);
        settings.coding_teardown_timeout = Duration::from_millis(800);
        let supervisor = Supervisor::new(settings).expect("supervisor");
        let channel = Channel::start(
            supervisor,
            ChannelConfig {
                port: 0,
                token: TOKEN.to_string(),
                provider: "openrouter".to_string(),
                model: MODEL.to_string(),
            },
        )
        .expect("channel");
        let port = channel.port();
        Self {
            dir,
            app_data,
            workspace,
            port,
            channel: Some(channel),
        }
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn start_coding(&self, prompt: &str, key: &str) -> Json {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string(BOT)),
            ("chat_id", Json::string("chat-1")),
        ]);
        let (status, response) = call(
            self.port,
            "POST",
            "/v1/coding/runs",
            Some(&[("Idempotency-Key", key)]),
            &body.to_string(),
        );
        assert_eq!(status, 201, "{response}");
        json::parse(&response).expect("run json")
    }

    pub fn detail(&self, run_id: &str) -> Json {
        get(self.port, &format!("/v1/runs/{run_id}/detail"))
    }

    pub fn wait_state(&self, run_id: &str, wanted: &str) -> Json {
        self.wait_for(run_id, |detail| run_state(detail) == wanted)
    }

    pub fn wait_terminal(&self, run_id: &str) -> Json {
        self.wait_for(run_id, |detail| {
            detail
                .get("run")
                .and_then(|run| run.get("terminal"))
                .and_then(Json::as_bool)
                == Some(true)
        })
    }

    pub fn wait_for(&self, run_id: &str, mut check: impl FnMut(&Json) -> bool) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let value = self.detail(run_id);
            if check(&value) {
                return value;
            }
            if Instant::now() >= deadline {
                panic!("run {run_id} never reached the expected state: {value}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn store(&self) -> Store {
        Store::open(paths::transcript_path(&self.app_data)).expect("store")
    }

    pub fn pending_approvals(&self, run_id: &str) -> Vec<Json> {
        let value = get(
            self.port,
            &format!("/v1/approvals?state=pending&run_id={run_id}"),
        );
        value.as_array().map(<[Json]>::to_vec).unwrap_or_default()
    }

    pub fn decide(&self, approval_id: &str, decision: &str, key: &str) -> Json {
        let body = Json::object(vec![("decision", Json::string(decision))]);
        let (status, response) = call(
            self.port,
            "POST",
            &format!("/v1/approvals/{approval_id}/decision"),
            Some(&[("Idempotency-Key", key)]),
            &body.to_string(),
        );
        assert_eq!(status, 200, "{response}");
        json::parse(&response).expect("decision json")
    }

    pub fn diff(&self, run_id: &str) -> Json {
        get(self.port, &format!("/v1/coding/runs/{run_id}/diff"))
    }

    pub fn discard(&self, run_id: &str) -> Json {
        let (status, response) = call(
            self.port,
            "POST",
            &format!("/v1/coding/runs/{run_id}/diff/discard"),
            None,
            "",
        );
        assert_eq!(status, 200, "{response}");
        json::parse(&response).expect("discard json")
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

pub fn setup_app_files(app_data: &Path, workspace: &Path, credential_ref: &str) {
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    std::fs::create_dir_all(app_data.join("bots")).expect("bots dir");
    write_policy_file(app_data, workspace);
    write_bot_file(app_data, workspace);
    write_provider_router(app_data, credential_ref);
}

fn write_policy_file(app_data: &Path, workspace: &Path) {
    let policy = Json::object(vec![
        ("policy_version", Json::string("1.0.0")),
        ("workspace", Json::string(workspace.to_string_lossy())),
        ("park_ttl_seconds", Json::from(60)),
        ("barred_classes", Json::Array(vec![Json::string("sign")])),
        (
            "allowlists",
            Json::object(vec![(
                "paths",
                Json::Array(vec![Json::object(vec![
                    ("id", Json::string("ws")),
                    ("value", Json::string(workspace.to_string_lossy())),
                    ("auto_allow", Json::from(true)),
                ])]),
            )]),
        ),
        ("caps", Json::object(vec![])),
        ("profile_by_bot", Json::object(vec![])),
    ]);
    std::fs::write(app_data.join("policy/policy.json"), policy.to_string()).expect("policy");
}

fn write_bot_file(app_data: &Path, workspace: &Path) {
    let bot = Json::object(vec![
        ("schema_version", Json::string("1.0.0")),
        ("id", Json::string(BOT)),
        ("name", Json::string("Coding bot")),
        ("face", Json::string("hutch-resident-1")),
        ("job_description", Json::string("Fixes code")),
        ("persona", Json::string("A careful coding bot")),
        (
            "tools",
            Json::Array(
                ["edit", "write", "delete", "shell", "read"]
                    .iter()
                    .map(|name| Json::string(*name))
                    .collect(),
            ),
        ),
        ("workspace", Json::string(workspace.to_string_lossy())),
        (
            "schedule",
            Json::object(vec![("kind", Json::string("manual"))]),
        ),
        ("triggers", Json::Array(vec![])),
        (
            "memory",
            Json::object(vec![("shared_with", Json::Array(vec![]))]),
        ),
    ]);
    std::fs::write(
        app_data.join("bots").join(format!("{BOT}.json")),
        bot.to_string(),
    )
    .expect("bot");
}

fn write_provider_router(app_data: &Path, credential_ref: &str) {
    let record = provider_record(
        "openrouter",
        ProviderKind::OpenRouter,
        "https://openrouter.ai/api/v1",
        credential_ref,
        vec![model(
            MODEL,
            Tier::Balanced,
            1_048_576,
            0.0000001,
            0.0000002,
            &["tools"],
            &["openrouter_tools"],
        )],
    );
    write_provider_record(app_data, &record).expect("provider");
    let mut bots = BTreeMap::new();
    bots.insert(
        BOT.to_string(),
        BotChoice {
            sticky: true,
            provider: Some("openrouter".to_string()),
            model: Some(MODEL.to_string()),
            variant: None,
            zdr: None,
            persistent: false,
        },
    );
    let router = router_config(&["openrouter"], default_rules(), bots);
    write_router_config(app_data, &router).expect("router");
}

pub fn call(
    port: u16,
    method: &str,
    path: &str,
    extra: Option<&[(&str, &str)]>,
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let extra: String = extra
        .map(|items| {
            items
                .iter()
                .map(|(name, value)| format!("{name}: {value}\r\n"))
                .collect()
        })
        .unwrap_or_default();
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
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

pub fn get(port: u16, path: &str) -> Json {
    let (status, body) = call(port, "GET", path, None, "");
    assert_eq!(status, 200, "{path}: {body}");
    json::parse(&body).expect("json")
}

pub fn run_state(detail: &Json) -> &str {
    detail
        .get("run")
        .and_then(|run| run.get("state"))
        .and_then(Json::as_str)
        .unwrap_or("")
}
