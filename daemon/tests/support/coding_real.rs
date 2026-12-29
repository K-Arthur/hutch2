//! Shared real-daemon HTTP helpers for ignored coding workspace proofs.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::{Pin, Supervisor};

pub const TOKEN: &str = "coding-workspace-real-token-0123456789";

pub fn open_channel(app_data: PathBuf) -> (Channel, u16) {
    let mut settings = super::config(
        app_data,
        None,
        Pin::zeroclaw_spike(),
        Duration::from_secs(1),
    );
    settings.coding_start_timeout = Duration::from_secs(30);
    settings.coding_turn_timeout = Duration::from_secs(300);
    settings.coding_teardown_timeout = Duration::from_secs(3);
    let supervisor = Supervisor::new(settings).expect("supervisor");
    let channel = Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: TOKEN.to_string(),
            provider: "unconfigured".to_string(),
            model: "unconfigured".to_string(),
        },
    )
    .expect("channel");
    let port = channel.port();
    (channel, port)
}

pub fn write_policy(app_data: &Path, repo: &Path) {
    let policy = Json::object(vec![
        (
            "policy_version",
            Json::string(hutch_policy::POLICY_CONFIG_VERSION),
        ),
        ("workspace", Json::string(repo.to_string_lossy())),
        ("park_ttl_seconds", Json::from(120)),
        ("barred_classes", Json::Array(vec![Json::string("sign")])),
        ("allowlists", Json::object(vec![])),
        ("caps", Json::object(vec![])),
        ("profile_by_bot", Json::object(vec![])),
    ]);
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    std::fs::write(app_data.join("policy/policy.json"), policy.to_string()).expect("policy");
}

pub fn add_and_trust(port: u16, repo: &Path) -> Json {
    let body = Json::object(vec![("path", Json::string(repo.to_string_lossy()))]);
    let (status, text) = request(port, "POST", "/v1/coding/workspaces", Some(&body));
    assert_eq!(status, 201, "workspace add: {text}");
    let workspace = json::parse(&text).expect("workspace");
    let id = workspace.get("id").and_then(Json::as_str).expect("ws id");
    let trust = Json::object(vec![("trusted", Json::from(true))]);
    let (status, text) = request(
        port,
        "POST",
        &format!("/v1/coding/workspaces/{id}/trust"),
        Some(&trust),
    );
    assert_eq!(status, 200, "trust: {text}");
    workspace
}

pub fn create_session(port: u16, workspace_id: &str, engine: &str, auth_mode: &str) -> Json {
    let body = Json::object(vec![
        ("engine", Json::string(engine)),
        ("workspace_id", Json::string(workspace_id)),
        ("model_source", Json::string("engine_native")),
        ("auth_mode", Json::string(auth_mode)),
        ("mode", Json::string("build")),
    ]);
    let (status, text) = request(port, "POST", "/v1/coding/sessions", Some(&body));
    assert_eq!(status, 201, "create session: {text}");
    json::parse(&text).expect("session")
}

pub fn get_json(port: u16, path: &str) -> Json {
    let (status, text) = request_raw(port, "GET", path, None);
    assert_eq!(status, 200, "GET {path}: {text}");
    json::parse(&text).expect("json response")
}

pub fn call_json(port: u16, method: &str, path: &str, body: Option<&Json>) -> Json {
    let (status, text) = request(port, method, path, body);
    assert_eq!(status, 200, "{method} {path}: {text}");
    json::parse(&text).expect("json response")
}

pub fn wait_run(port: u16, run_id: &str, timeout: Duration) -> Json {
    let deadline = Instant::now() + timeout;
    loop {
        approve_pending(port, run_id);
        let detail = get_json(port, &format!("/v1/runs/{run_id}/detail"));
        let terminal = detail
            .get("run")
            .and_then(|run| run.get("terminal"))
            .and_then(Json::as_bool)
            .unwrap_or(false);
        if terminal {
            return detail;
        }
        assert!(Instant::now() < deadline, "run timed out: {detail}");
        std::thread::sleep(Duration::from_millis(120));
    }
}

fn approve_pending(port: u16, run_id: &str) {
    let path = format!("/v1/approvals?state=pending&run_id={run_id}");
    let (status, text) = request_raw(port, "GET", &path, None);
    if status != 200 {
        return;
    }
    let Ok(Json::Array(items)) = json::parse(&text) else {
        return;
    };
    for approval in items {
        let id = approval.get("id").and_then(Json::as_str).unwrap_or("");
        println!("REAL_CODING_APPROVAL {approval}");
        let body = Json::object(vec![("decision", Json::string("approve_once"))]);
        let (status, response) = request(
            port,
            "POST",
            &format!("/v1/approvals/{id}/decision"),
            Some(&body),
        );
        assert_eq!(status, 200, "approval decision: {response}");
    }
}

pub fn run_state(detail: &Json) -> String {
    detail
        .get("run")
        .and_then(|run| run.get("state"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

pub fn request(port: u16, method: &str, path: &str, body: Option<&Json>) -> (u16, String) {
    request_raw(port, method, path, body)
}

pub fn request_raw(port: u16, method: &str, path: &str, body: Option<&Json>) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("timeout");
    let body_text = body.map(|value| value.to_string()).unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {TOKEN}\r\nIdempotency-Key: real-coding-{}-{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body_text}",
        std::process::id(),
        hutch_daemon::time::unix_millis(),
        body_text.len()
    );
    stream.write_all(request.as_bytes()).expect("write request");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read response");
    let (head, body) = response.split_once("\r\n\r\n").expect("http response");
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .expect("status");
    (status, body.to_string())
}
