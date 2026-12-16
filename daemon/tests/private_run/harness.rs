use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::types::{ProviderKind, Tier};
use hutch_daemon::provider::{write_provider_record, write_router_config};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Pin, Supervisor, SupervisorConfig, paths};

use crate::provider::{default_rules, local_model, model, provider_record, router_config};
use crate::support::{TestDir, config, pin_for, write_fake, write_policy};

pub const TOKEN: &str = "private-test-token-0123456789";

pub const APPROVAL_SCRIPT: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

session = None
prompt_id = None
perm_id = None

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
        params = message.get("params", {})
        sid = params.get("sessionId", session)
        prompt_text = params.get("prompt", "")
        update = lambda body: emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": body}})
        update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ECHO:" + prompt_text}})
        update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ASSISTANT-SECRET"}})
        update({"sessionUpdate": "tool_call", "toolCallId": "call-1", "name": "shell", "title": "Action", "rawInput": {"tool": "shell", "command": "echo hi"}, "status": "pending", "kind": "execute", "content": [{"type": "content", "content": {"type": "text", "text": "command: echo hi"}}]})
        perm_id = "perm-1"
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"kind": "allow_once", "optionId": "allow-once"}, {"kind": "reject_once", "optionId": "reject-once"}], "toolCall": {"toolCallId": "approval-source-1", "name": "shell", "title": "Approve shell?", "kind": "execute", "status": "pending", "rawInput": {"tool": "shell", "command": "echo hi"}, "content": [{"type": "content", "content": {"type": "text", "text": "command: echo hi"}}]}}})
    elif method == "session/cancel":
        sid = message.get("params", {}).get("sessionId", session)
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled", "content": ""}})
            prompt_id = None
    elif method is None and request_id == perm_id:
        outcome = (message.get("result") or {}).get("outcome", {}).get("optionId")
        if outcome == "allow-once":
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "completed", "name": "shell", "rawOutput": "ok"}}})
        else:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "failed", "name": "shell", "rawOutput": "Denied by user"}}})
        perm_id = None
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": session, "stopReason": "end_turn", "content": "ASSISTANT-SECRET"}})
            prompt_id = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

pub struct Harness {
    _dir: TestDir,
    app_data: PathBuf,
    channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str, script: &str) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        write_policy(&app_data, &dir.path().join("workspace"), 60);
        write_providers(&app_data);
        let binary = write_fake(dir.path(), "acp", script);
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
            app_data,
            _dir: dir,
            channel: Some(channel),
            port,
        }
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn open_store(&self) -> Store {
        Store::open(paths::transcript_path(&self.app_data)).expect("store")
    }

    pub fn create_private(&self, prompt: &str, key: &str) -> (u16, Json) {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string("default")),
            ("private", Json::from(true)),
            ("model_override", Json::string("cloud-model")),
            ("provider", Json::string("openrouter")),
        ]);
        self.post("/v1/runs", Some(key), &body.to_string())
    }

    pub fn decide(&self, approval_id: &str, key: &str) -> (u16, Json) {
        self.post(
            &format!("/v1/approvals/{approval_id}/decision"),
            Some(key),
            r#"{"decision":"approve_once"}"#,
        )
    }

    pub fn post(&self, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
        call(self.port, "POST", path, key, body)
    }

    pub fn get(&self, path: &str) -> (u16, Json) {
        call(self.port, "GET", path, None, "")
    }

    pub fn get_ok(&self, path: &str) -> Json {
        let (status, value) = self.get(path);
        assert_eq!(status, 200, "{path}: {value}");
        value
    }

    pub fn wait_for_pending(&self, run_id: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let approvals = self.get_ok("/v1/approvals?state=pending");
            if let Some(approval) = approvals.as_array().and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("run_id").and_then(Json::as_str) == Some(run_id))
            }) {
                return approval.clone();
            }
            if Instant::now() >= deadline {
                panic!("no pending private approval for {run_id}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn wait_for_terminal(&self, run_id: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let run = self.get_ok(&format!("/v1/runs/{run_id}"));
            if run.get("terminal").and_then(Json::as_bool) == Some(true) {
                return run;
            }
            if Instant::now() >= deadline {
                panic!("run {run_id} never finished: {run}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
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

fn write_providers(app_data: &Path) {
    let cloud = provider_record(
        "openrouter",
        ProviderKind::OpenRouter,
        "http://127.0.0.1:9/v1",
        "env:PRIVATE_TEST_KEY",
        vec![model(
            "cloud-model",
            Tier::Balanced,
            8000,
            0.000001,
            0.000002,
            &[],
            &[],
        )],
    );
    let local = provider_record(
        "ollama",
        ProviderKind::Ollama,
        "http://127.0.0.1:9/v1",
        "env:PRIVATE_TEST_LOCAL",
        vec![local_model("local-model", 8000)],
    );
    write_provider_record(app_data, &cloud).expect("cloud provider");
    write_provider_record(app_data, &local).expect("local provider");
    let router = router_config(&["openrouter", "ollama"], default_rules(), BTreeMap::new());
    write_router_config(app_data, &router).expect("router");
}

fn call(port: u16, method: &str, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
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
    let value = json::parse(&body).unwrap_or(Json::Null);
    (status, value)
}
