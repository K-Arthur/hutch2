//! Harness for end-to-end runs against the real pinned ZeroClaw binary.
//!
//! Set `HUTCH_ZEROCLAW_BIN` to a ZeroClaw 0.9.0 binary and run these tests with
//! `--ignored`. The daemon, supervisor, provider proxy, router and policy are
//! the real ones; only the model is scripted, by `scripts/spike/p0_stub_model.py`,
//! which Hutch's router reaches as an OpenAI-compatible provider.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::{ProviderKind, Tier};
use hutch_daemon::supervisor::Supervisor;

use crate::provider_support::{
    MemoryCredentials, TestDir, default_rules, model, provider_record, router_config, setup,
};

pub const TOKEN: &str = "zeroclaw-real-token-0123456789";

pub fn real_binary() -> PathBuf {
    let path = std::env::var_os("HUTCH_ZEROCLAW_BIN")
        .map(PathBuf::from)
        .expect("set HUTCH_ZEROCLAW_BIN to the pinned ZeroClaw 0.9.0 binary");
    let version = Command::new(&path)
        .arg("--version")
        .output()
        .expect("zeroclaw --version");
    let version = String::from_utf8_lossy(&version.stdout);
    assert!(
        version.starts_with("zeroclaw 0.9.0 (6c78ba5)"),
        "not the pin: {version}"
    );
    path
}

/// The scripted model, served by the Python stub on a free loopback port.
pub struct StubModel {
    child: Child,
    stdin: Option<ChildStdin>,
    pub port: u16,
    pub log: PathBuf,
}

impl StubModel {
    pub fn start(dir: &Path) -> Self {
        let script =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/spike/p0_stub_model.py");
        let log = dir.join("model-calls.jsonl");
        let mut child = Command::new("python3")
            .arg("-I")
            .arg(&script)
            .arg("--serve")
            .arg("--log")
            .arg(&log)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start the scripted model");
        let stdin = child.stdin.take();
        let mut line = String::new();
        BufReader::new(child.stdout.take().expect("stdout"))
            .read_line(&mut line)
            .expect("port line");
        let port = line.trim().parse().expect("port");
        Self {
            child,
            stdin,
            port,
            log,
        }
    }

    pub fn calls(&self) -> Vec<Json> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| json::parse(line).ok())
            .collect()
    }
}

impl Drop for StubModel {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}

pub struct RealHarness {
    pub dir: TestDir,
    pub app_data: PathBuf,
    pub model: StubModel,
    pub channel: Option<Channel>,
    pub port: u16,
    bridge: bool,
}

impl RealHarness {
    pub fn new(name: &str) -> Self {
        Self::build(name, false)
    }

    /// As `new`, with Hutch's agent bridge offered to the engine, so granted
    /// Hutch tools (browser use among them) reach the agent.
    #[allow(dead_code)]
    pub fn with_bridge(name: &str) -> Self {
        Self::build(name, true)
    }

    fn build(name: &str, bridge: bool) -> Self {
        let binary = real_binary();
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let stub = StubModel::start(dir.path());
        let provider = provider_record(
            "stub",
            ProviderKind::OpenAi,
            &format!("http://127.0.0.1:{}/v1", stub.port),
            "env:STUB_MODEL_KEY",
            vec![model(
                "p0-stub",
                Tier::Balanced,
                128_000,
                0.000001,
                0.000002,
                &[],
                &["none"],
            )],
        );
        let rules = default_rules();
        setup(
            &app_data,
            vec![provider],
            router_config(&["stub"], rules, Default::default()),
        );
        let (channel, port) = launch(&app_data, &binary, bridge);
        Self {
            dir,
            app_data,
            model: stub,
            channel: Some(channel),
            port,
            bridge,
        }
    }

    /// Stops the daemon and starts a new one on the same app data and engine.
    pub fn restart(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
        let (channel, port) = launch(&self.app_data, &real_binary(), self.bridge);
        self.channel = Some(channel);
        self.port = port;
    }

    pub fn call(&self, method: &str, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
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
            .and_then(|v| v.parse().ok())
            .expect("status");
        let body = response
            .split_once("\r\n\r\n")
            .map(|(_, body)| body)
            .unwrap_or("");
        (status, json::parse(body).unwrap_or(Json::Null))
    }

    /// Creates an agent with its own workspace holding `secret.txt`.
    pub fn create_agent(&self, id: &str) -> PathBuf {
        self.create_agent_with_tools(id, &["file_read"])
    }

    /// Creates an agent with these tools and its own workspace.
    pub fn create_agent_with_tools(&self, id: &str, tools: &[&str]) -> PathBuf {
        let tools = tools
            .iter()
            .map(|tool| format!("\"{tool}\""))
            .collect::<Vec<_>>()
            .join(",");
        let workspace = self.dir.path().join(format!("ws-{id}"));
        std::fs::create_dir_all(&workspace).expect("workspace");
        std::fs::write(workspace.join("secret.txt"), format!("secret of {id}\n")).expect("secret");
        let body = format!(
            r#"{{"id":"{id}","name":"{id}","face":"robot","job_description":"{id} work","persona":"Be brief.","tools":[{tools}],"workspace":"{}","schedule":{{"kind":"manual"}}}}"#,
            workspace.display()
        );
        let (status, view) = self.call(
            "POST",
            "/v1/agents",
            Some(&format!("create-{id}-key")),
            &body,
        );
        assert_eq!(status, 201, "{view}");
        std::fs::canonicalize(workspace).expect("canonical")
    }

    pub fn start_run(&self, agent: &str, prompt: &str, key: &str) -> String {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string(agent)),
        ]);
        let (status, run) = self.call("POST", "/v1/runs", Some(key), &body.to_string());
        assert_eq!(status, 201, "{run}");
        run.get("id")
            .and_then(Json::as_str)
            .expect("run id")
            .to_string()
    }

    pub fn wait_terminal(&self, run_id: &str) -> String {
        self.wait_terminal_within(run_id, Duration::from_secs(90))
    }

    /// For runs that start a real browser, which a debug build starts slowly.
    pub fn wait_terminal_within(&self, run_id: &str, limit: Duration) -> String {
        let deadline = Instant::now() + limit;
        loop {
            let (_, run) = self.call("GET", &format!("/v1/runs/{run_id}"), None, "");
            let state = run
                .get("state")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            if matches!(
                state.as_str(),
                "completed" | "cancelled" | "failed" | "interrupted"
            ) {
                return state;
            }
            assert!(Instant::now() < deadline, "run {run_id} did not end: {run}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn post_message(&self, conversation: &str, key: &str, text: &str) {
        let body = Json::object(vec![("text", Json::string(text))]).to_string();
        let path = format!("/v1/conversations/{conversation}/messages");
        let (status, posted) = self.call("POST", &path, Some(key), &body);
        assert_eq!(status, 202, "{posted}");
    }

    /// The agent's messages in a conversation, waiting for `wanted` of them.
    pub fn agent_replies(&self, conversation: &str, wanted: usize) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(90);
        let path = format!("/v1/conversations/{conversation}/messages?limit=200");
        loop {
            let (_, page) = self.call("GET", &path, None, "");
            let replies: Vec<String> = page
                .get("items")
                .and_then(Json::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter(|item| {
                            item.get("author")
                                .and_then(|a| a.get("kind"))
                                .and_then(Json::as_str)
                                == Some("agent")
                        })
                        .filter_map(|item| {
                            item.get("text").and_then(Json::as_str).map(str::to_string)
                        })
                        .collect()
                })
                .unwrap_or_default();
            if replies.len() >= wanted || Instant::now() > deadline {
                return replies;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Everything the agent said in a run, joined, from the transcript.
    pub fn agent_text(&self, run_id: &str) -> String {
        let (_, transcript) = self.call("GET", &format!("/v1/runs/{run_id}/transcript"), None, "");
        transcript.to_string()
    }
}

fn launch(app_data: &Path, binary: &Path, bridge: bool) -> (Channel, u16) {
    let size = std::fs::metadata(binary).expect("binary").len();
    let digest = hutch_daemon::sha256::sha256_file(binary).expect("hash");
    let pin = hutch_daemon::supervisor::Pin::new("0.9.0", "6c78ba59", size, &digest).expect("pin");
    let mut settings = hutch_daemon::supervisor::SupervisorConfig::new(app_data.to_path_buf());
    settings.binary = Some(binary.to_path_buf());
    settings.pin = pin;
    if bridge {
        settings.bridge_command = Some(PathBuf::from(env!("CARGO_BIN_EXE_hutch-daemon")));
    }
    settings.start_timeout = Duration::from_secs(60);
    settings.health_interval = Duration::from_secs(30);
    settings.health_timeout = Duration::from_secs(5);
    settings.credential_store = Some(Arc::new(
        MemoryCredentials::new().with("env:STUB_MODEL_KEY", "stub-key"),
    ));
    let mut supervisor = Supervisor::new(settings).expect("supervisor");
    supervisor.start().expect("start the real engine");
    let channel = Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: TOKEN.to_string(),
            provider: "stub".to_string(),
            model: "p0-stub".to_string(),
        },
    )
    .expect("channel");
    let port = channel.port();
    (channel, port)
}

impl Drop for RealHarness {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
    }
}
