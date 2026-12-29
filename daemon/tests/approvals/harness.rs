use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Pin, Supervisor, SupervisorConfig, paths};

use crate::support::{TestDir, config, pin_for, write_fake, write_policy};

pub const TOKEN: &str = "approval-test-token-0123456789";

const SCRIPT: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

session = None
prompt_id = None
perm_id = None
sid = None

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    method = message.get("method")
    request_id = message.get("id")
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        prompt_id = request_id
        sid = message.get("params", {}).get("sessionId", session)
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": "call-1", "name": __TOOL__, "title": "Action", "rawInput": __RAW__, "status": "pending", "kind": "execute", "content": [{"type": "content", "content": {"type": "text", "text": __SUMMARY__}}]}}})
        perm_id = "perm-1"
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"}, {"optionId": "reject-once"}], "toolCall": {"toolCallId": "approval-uuid", "name": __TOOL__, "title": "Action", "kind": "execute", "status": "pending", "rawInput": __RAW__, "content": [{"type": "content", "content": {"type": "text", "text": __SUMMARY__}}]}}})
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled", "content": "stopped"}})
            prompt_id = None
    elif method is None and request_id == perm_id:
        outcome = message.get("result", {}).get("outcome", {}).get("optionId")
        if outcome == "allow-once":
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "completed", "name": __TOOL__, "rawOutput": "ok"}}})
        else:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "failed", "name": __TOOL__, "rawOutput": "Denied by user"}}})
        perm_id = None
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": "done"}})
            prompt_id = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

pub struct Harness {
    dir: TestDir,
    app_data: PathBuf,
    binary: PathBuf,
    pin: Pin,
    channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str, tool: &str, raw_input: &Json, summary: &str, ttl: u32) -> Self {
        let dir = TestDir::new(name);
        write_policy(&dir.app_data(), &dir.path().join("workspace"), ttl);
        let script = SCRIPT
            .replace("__TOOL__", &Json::string(tool).to_string())
            .replace("__RAW__", &raw_input.to_string())
            .replace("__SUMMARY__", &Json::string(summary).to_string());
        let binary = write_fake(dir.path(), "acp", &script);
        let pin = pin_for(&binary, "0.9.1", name);
        let mut supervisor = Supervisor::new(settings(&dir, &binary, &pin)).expect("supervisor");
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
            app_data: dir.app_data(),
            dir,
            binary,
            pin,
            channel: Some(channel),
            port,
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

    pub fn open_store(&self) -> Store {
        Store::open(paths::transcript_path(&self.app_data)).expect("open store")
    }

    #[allow(dead_code)]
    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn rule_events(&self) -> Vec<Json> {
        self.open_store()
            .records()
            .expect("records")
            .into_iter()
            .filter(|record| record.get("type").and_then(Json::as_str) == Some("standing_rule"))
            .collect()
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

pub fn execute(tool: &str, command: &str) -> (Json, String) {
    let raw = Json::object(vec![
        ("tool", Json::string(tool)),
        ("command", Json::string(command)),
    ]);
    (raw, format!("command: {command}"))
}

pub fn send(url: &str) -> (Json, String) {
    let raw = Json::object(vec![
        ("tool", Json::string("http_request")),
        ("url", Json::string(url)),
    ]);
    (raw, format!("method: POST, url: {url}"))
}

pub fn call(port: u16, method: &str, path: &str, key: Option<&str>, body: &str) -> (u16, String) {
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

pub fn get(port: u16, path: &str) -> Json {
    let (status, body) = call(port, "GET", path, None, "");
    assert_eq!(status, 200, "{path}: {body}");
    json::parse(&body).expect("json")
}

pub fn create_run(port: u16, prompt: &str, key: &str) -> String {
    let body = Json::object(vec![
        ("prompt", Json::string(prompt)),
        ("bot_id", Json::string("default")),
    ])
    .to_string();
    let (status, body) = call(port, "POST", "/v1/runs", Some(key), &body);
    assert_eq!(status, 201, "{body}");
    json::parse(&body)
        .expect("json")
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string()
}

pub fn detail(port: u16, run_id: &str) -> Json {
    get(port, &format!("/v1/runs/{run_id}/detail"))
}

pub fn wait_for_state(port: u16, run_id: &str, wanted: &str) -> Json {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let value = detail(port, run_id);
        let state = value
            .get("run")
            .and_then(|run| run.get("state"))
            .and_then(Json::as_str)
            .unwrap_or("");
        if state == wanted {
            return value;
        }
        if Instant::now() >= deadline {
            panic!("run {run_id} never reached {wanted}: {value}");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub fn wait_for_approval(port: u16) -> Json {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let approvals = get(port, "/v1/approvals");
        if let Some(approval) = approvals.as_array().and_then(|items| {
            items
                .iter()
                .find(|item| item.get("state").and_then(Json::as_str) == Some("pending"))
        }) {
            return approval.clone();
        }
        if Instant::now() >= deadline {
            panic!("no pending approval appeared");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub fn wait_for_approval_state(port: u16, approval_id: &str, wanted: &str) -> Json {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        let value = get(port, &format!("/v1/approvals/{approval_id}"));
        if value.get("state").and_then(Json::as_str) == Some(wanted) {
            return value;
        }
        if Instant::now() >= deadline {
            panic!("approval {approval_id} never reached {wanted}: {value}");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub fn decide(
    port: u16,
    approval_id: &str,
    key: &str,
    decision: &str,
    rule: Option<&str>,
) -> (u16, Json) {
    let body = match rule {
        Some(rule) => format!(r#"{{"decision":"{decision}","standing_rule":{rule}}}"#),
        None => format!(r#"{{"decision":"{decision}"}}"#),
    };
    let (status, body) = call(
        port,
        "POST",
        &format!("/v1/approvals/{approval_id}/decision"),
        Some(key),
        &body,
    );
    (status, json::parse(&body).expect("json"))
}

pub fn rules(port: u16) -> Vec<Json> {
    get(port, "/v1/standing-rules")
        .as_array()
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
}

pub fn create_rule(port: u16, key: &str, body: &str) -> (u16, Json) {
    let (status, body) = call(port, "POST", "/v1/standing-rules", Some(key), body);
    (status, json::parse(&body).expect("json"))
}

pub fn edit_rule(port: u16, id: &str, key: &str, body: &str) -> (u16, Json) {
    let (status, body) = call(
        port,
        "PATCH",
        &format!("/v1/standing-rules/{id}"),
        Some(key),
        body,
    );
    (status, json::parse(&body).expect("json"))
}

pub fn revoke_rule(port: u16, id: &str, key: &str) -> (u16, Json) {
    let (status, body) = call(
        port,
        "POST",
        &format!("/v1/standing-rules/{id}/revoke"),
        Some(key),
        "",
    );
    (status, json::parse(&body).expect("json"))
}

pub fn future(seconds: u64) -> String {
    hutch_daemon::time::add_seconds(&hutch_daemon::time::now_rfc3339(), seconds)
        .expect("future timestamp")
}
