#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::capability::{hosted_responses_capability, persistent_execution_modes};
use hutch_daemon::provider::{
    BotChoice, ModelMetadata, ProviderKind, ProviderRecord, RouterConfig, Tier,
    write_provider_record,
};
use hutch_daemon::store::{RunDetail, Store};
use hutch_daemon::supervisor::{Supervisor, paths};

use crate::harness_support::{TestDir, config, pin_for, write_fake};
use crate::provider_support::*;

pub const TOKEN: &str = "persistent-test-token-0123456789";

pub const FAKE_ACP: &str = include_str!("fake_acp.py");

pub struct Harness {
    pub dir: TestDir,
    pub app_data: PathBuf,
    pub channel: Option<Channel>,
    pub port: u16,
}

pub struct Options<'a> {
    pub base: &'a str,
    pub marker: Option<&'a str>,
    pub pass_on_turn: u32,
    pub cancel_mode: bool,
    pub caps: &'a str,
}

impl Harness {
    pub fn new(name: &str, options: Options<'_>) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = app_data.join("workspace");
        crate::provider_support::write_policy(&app_data, &workspace, options.caps);
        let provider = provider_with_base(
            "openai",
            ProviderKind::OpenAi,
            options.base,
            persistent_model(),
        );
        write_provider_record(&app_data, &provider).expect("provider");
        write_router(&app_data);
        write_request_spec(&app_data);
        let script = fake_script(&options, &workspace);
        let channel = start_channel(name, dir.path(), &app_data, &script);
        let port = channel.port();
        Self {
            dir,
            app_data,
            channel: Some(channel),
            port,
        }
    }
}

fn write_router(app_data: &Path) {
    let mut bots = BTreeMap::new();
    bots.insert(
        "default".to_string(),
        BotChoice {
            sticky: true,
            provider: Some("openai".to_string()),
            model: Some("gpt-5.1".to_string()),
            variant: None,
            zdr: None,
            persistent: false,
        },
    );
    let router = RouterConfig {
        contract_version: hutch_daemon::provider::CONTRACT_VERSION.to_string(),
        provider_order: vec!["openai".to_string()],
        difficulty_rules: default_rules(),
        bots,
        pinned_notes: BTreeMap::new(),
        intent_checker: None,
    };
    hutch_daemon::provider::write_router_config(app_data, &router).expect("router");
}

fn write_request_spec(app_data: &Path) {
    std::fs::create_dir_all(app_data.join("zeroclaw")).expect("config dir");
    std::fs::write(
        app_data.join("zeroclaw/request.json"),
        request_spec().to_string(),
    )
    .expect("request spec");
}

fn fake_script(options: &Options<'_>, workspace: &Path) -> String {
    let marker_path = options.marker.map(|relative| workspace.join(relative));
    let marker_text = marker_path
        .map(|path| format!("{:?}", path.display().to_string()))
        .unwrap_or_else(|| "None".to_string());
    FAKE_ACP
        .replace("__MARKER__", &marker_text)
        .replace("__PASS_ON_TURN__", &options.pass_on_turn.to_string())
        .replace(
            "__CANCEL_MODE__",
            if options.cancel_mode { "True" } else { "False" },
        )
}

fn start_channel(name: &str, dir: &Path, app_data: &Path, script: &str) -> Channel {
    let fake = write_fake(dir, "persistent-acp", script);
    let pin = pin_for(&fake, "0.9.0", name);
    let mut settings = config(
        app_data.to_path_buf(),
        Some(fake),
        pin,
        Duration::from_secs(2),
    );
    settings.credential_store = Some(Arc::new(
        MemoryCredentials::new().with("env:OPENAI_TEST", "open-secret"),
    ));
    let mut supervisor = Supervisor::new(settings).expect("supervisor");
    supervisor.start().expect("start");
    Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: TOKEN.to_string(),
            provider: "openai".to_string(),
            model: "gpt-5.1".to_string(),
        },
    )
    .expect("channel")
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

pub fn persistent_model() -> ModelMetadata {
    let mut model = crate::provider_support::model(
        "gpt-5.1",
        Tier::Balanced,
        100_000,
        0.00000002,
        0.0000005,
        &["tools", "streaming"],
        &["openai_functions"],
    );
    model.execution_modes = persistent_execution_modes();
    model.responses_api =
        hosted_responses_capability(ProviderKind::OpenAi, true, true, "2026-12-23T00:00:00Z");
    model
}

pub fn provider_with_base(
    id: &str,
    kind: ProviderKind,
    base: &str,
    model: ModelMetadata,
) -> ProviderRecord {
    provider_record(
        id,
        kind,
        &format!("{base}/v1"),
        "env:OPENAI_TEST",
        vec![model],
    )
}

fn request_spec() -> Json {
    json::parse(
        r#"{"model":"gpt-5.1","stream":true,"max_tokens":256,"messages":[{"role":"system","content":"Be careful."},{"role":"user","content":"Finish the task."}],"tools":[{"type":"function","function":{"name":"shell","parameters":{"type":"object"}}}]}"#,
    )
    .expect("json")
}

fn responses_sse(id: &str, text: &str) -> String {
    let delta = format!(
        "data: {{\"type\":\"response.output_text.delta\",\"delta\":{}}}\n\n",
        Json::string(text)
    );
    let completed = format!(
        "data: {{\"type\":\"response.completed\",\"response\":{{\"id\":\"{id}\",\"model\":\"gpt-5.1\",\"status\":\"completed\",\"output\":[{{\"type\":\"message\",\"content\":[{{\"type\":\"output_text\",\"text\":{}}}]}}],\"usage\":{{\"input_tokens\":100,\"output_tokens\":10}}}}}}\n\n",
        Json::string(text)
    );
    format!("{delta}{completed}")
}

pub fn responses_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if !request.path.ends_with("/responses") {
            return MockResponse {
                status: 404,
                body: "{}".to_string(),
            };
        }
        let body = request.json();
        let chained = body
            .get("previous_response_id")
            .and_then(Json::as_str)
            .is_some();
        let (id, text) = if chained {
            ("resp-2", "final answer")
        } else {
            ("resp-1", "draft one")
        };
        MockResponse {
            status: 200,
            body: responses_sse(id, text),
        }
    }))
}

pub fn call(
    port: u16,
    method: &str,
    path: &str,
    extra: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let extra: String = extra
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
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

pub fn start_run(port: u16, body: &Json, key: &str) -> (u16, Json) {
    let (status, response) = call(
        port,
        "POST",
        "/v1/runs",
        &[("Idempotency-Key", key)],
        &body.to_string(),
    );
    (status, json::parse(&response).expect("json response"))
}

pub fn wait_terminal(app_data: &Path, run_id: &str) -> RunDetail {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Ok(store) = Store::open(paths::transcript_path(app_data))
            && let Some(detail) = store.run(run_id).expect("detail")
            && detail.run.terminal
        {
            return detail;
        }
        if Instant::now() >= deadline {
            panic!("run {run_id} did not become terminal");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub fn at<'a>(value: &'a Json, path: &[&str]) -> &'a Json {
    let mut current = value;
    for key in path {
        current = current.get(key).expect("json path");
    }
    current
}

pub fn events_of<'a>(detail: &'a RunDetail, kind: &str) -> Vec<&'a Json> {
    detail
        .events
        .iter()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some(kind))
        .collect()
}

pub const SECRET: &str = "open-secret";

pub fn export_persistent(port: u16, format: &str, run_id: &str) -> Json {
    let body = Json::object(vec![
        ("format", Json::string(format)),
        ("run_ids", Json::array(vec![Json::string(run_id)])),
        (
            "session",
            Json::object(vec![
                ("id", Json::string("persistent-export")),
                ("title", Json::string("Persistent task")),
                ("kind", Json::string("chat")),
                ("assistant_id", Json::string("default")),
                ("assistant_name", Json::string("Hutch")),
            ]),
        ),
    ]);
    let (status, response) = call(
        port,
        "POST",
        "/v1/exports/transcript",
        &[],
        &body.to_string(),
    );
    assert_eq!(status, 200, "{response}");
    json::parse(&response).expect("export response")
}

pub fn assert_persistent_markdown(md: &str, run_id: &str) {
    assert!(md.contains(&format!("## Run 1 — {run_id}")));
    assert!(md.contains("**Execution mode:** persistent"));
    assert!(md.contains("**Verification:** verified"));
    assert!(md.contains("### Working turns"));
    assert!(md.contains("#### Verification — attempt 1, step 1: failed"));
    assert!(md.contains("#### Verification — attempt 2, step 2: passed"));
    assert!(!md.contains(SECRET), "markdown leaked the secret");
    assert!(md.contains("[redacted]"));
}

pub fn assert_persistent_json(content: &str) {
    assert!(!content.contains(SECRET), "json leaked the secret");
    assert!(content.contains("[redacted]"));
    let parsed = json::parse(content).expect("export document");
    let run = parsed
        .get("runs")
        .and_then(Json::as_array)
        .and_then(|runs| runs.first())
        .expect("run");
    assert_eq!(
        run.get("run")
            .and_then(|value| value.get("execution_mode"))
            .and_then(Json::as_str),
        Some("persistent")
    );
    assert_eq!(
        run.get("run")
            .and_then(|value| value.get("verification"))
            .and_then(|value| value.get("verified"))
            .and_then(Json::as_bool),
        Some(true)
    );
    let events = run.get("events").and_then(Json::as_array).expect("events");
    let count = |kind: &str| {
        events
            .iter()
            .filter(|event| event.get("type").and_then(Json::as_str) == Some(kind))
            .count()
    };
    assert_eq!(count("persistent.step"), 2);
    assert_eq!(count("verification.check"), 2);
}
