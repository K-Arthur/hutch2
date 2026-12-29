#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::Supervisor;

use crate::support::{self, TestDir, config, pin_for, write_fake};

pub const TOKEN: &str = "agents-test-token-0123456789";

/// Records every session/new and, per prompt, the status the proxy answered
/// with this agent's own token. A prompt of HOLD waits for session/cancel.
pub const AGENT_ACP: &str = r#"#!/usr/bin/env python3
import json, os, sys, tomllib, urllib.error, urllib.request
from pathlib import Path

config_dir = Path(os.environ["ZEROCLAW_CONFIG_DIR"])
log = config_dir / "acp-log.jsonl"
sessions = {}

def emit(value):
    print(json.dumps(value), flush=True)

def record(entry):
    with log.open("a") as handle:
        handle.write(json.dumps(entry) + "\n")

def proxy_status(agent):
    alias = "hutch_" + agent.encode().hex()
    with (config_dir / "config.toml").open("rb") as handle:
        uri = tomllib.load(handle)["providers"]["models"]["custom"][alias]["uri"]
    key = os.environ.get("ZEROCLAW_providers__models__custom__%s__api_key" % alias, "")
    request = urllib.request.Request(uri.rstrip("/") + "/chat/completions",
        data=b'{"model":"x","messages":[{"role":"user","content":"hi"}]}',
        headers={"Content-Type": "application/json", "Authorization": "Bearer " + key}, method="POST")
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code

held = None
for line in sys.stdin:
    try:
        message = json.loads(line)
    except Exception:
        continue
    rid, method, params = message.get("id"), message.get("method"), message.get("params", {})
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": rid, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        sid = "sess-%s-%s" % (os.getpid(), rid)
        sessions[sid] = params.get("agentAlias")
        record({"event": "new", "agent": params.get("agentAlias"), "cwd": params.get("cwd"), "pid": os.getpid()})
        emit({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": sid}})
    elif method == "session/prompt":
        sid = params.get("sessionId")
        prompt = params.get("prompt")
        text = prompt if isinstance(prompt, str) else " ".join(p.get("text", "") for p in prompt)
        if text.strip() == "HOLD":
            held = (rid, sid)
            record({"event": "held", "agent": sessions.get(sid)})
            continue
        record({"event": "prompt", "agent": sessions.get(sid), "proxy": proxy_status(sessions.get(sid))})
        emit({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": sid, "stopReason": "end_turn"}})
    elif method == "session/cancel":
        if rid is not None:
            emit({"jsonrpc": "2.0", "id": rid, "result": {}})
        if held is not None:
            hid, sid = held
            record({"event": "after_cancel", "agent": sessions.get(sid), "proxy": proxy_status(sessions.get(sid))})
            emit({"jsonrpc": "2.0", "id": hid, "result": {"sessionId": sid, "stopReason": "cancelled"}})
            held = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": rid, "result": {"stopped": True}})
"#;

pub struct Harness {
    pub dir: TestDir,
    pub channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str) -> Self {
        Self::build(name, false)
    }

    /// A harness whose secrets go to a permissioned file under its own app
    /// data, never the OS keychain, for tests that store a secret.
    pub fn with_file_secrets(name: &str) -> Self {
        Self::build(name, true)
    }

    fn build(name: &str, file_secrets: bool) -> Self {
        let dir = TestDir::new(name);
        support::write_policy(&dir.app_data(), &dir.path().join("workspace"), 60);
        let fake = write_fake(dir.path(), "acp", AGENT_ACP);
        let pin = pin_for(&fake, "0.9.0", name);
        let mut settings = config(dir.app_data(), Some(fake), pin, Duration::from_secs(2));
        if file_secrets {
            settings.credential_store = Some(std::sync::Arc::new(
                hutch_daemon::provider::SystemCredentials::file_store(&dir.app_data()),
            ));
        }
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
        let port = channel.port();
        Self {
            dir,
            channel: Some(channel),
            port,
        }
    }

    pub fn app_data(&self) -> PathBuf {
        self.dir.app_data()
    }

    pub fn call(
        &self,
        method: &str,
        path: &str,
        key: Option<&str>,
        body: &str,
    ) -> (u16, String, Json) {
        let extra = key
            .map(|key| format!("Idempotency-Key: {key}\r\n"))
            .unwrap_or_default();
        let (status, head, body) = raw_call(self.port, method, path, Some(TOKEN), &extra, body);
        (status, head, json::parse(&body).unwrap_or(Json::Null))
    }

    pub fn log(&self) -> Vec<Json> {
        let path = self.app_data().join("zeroclaw/acp-log.jsonl");
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| json::parse(line).ok())
            .collect()
    }

    pub fn wait_log(&self, event: &str, agent: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(entry) = self.log().into_iter().find(|entry| {
                entry.get("event").and_then(Json::as_str) == Some(event)
                    && entry.get("agent").and_then(Json::as_str) == Some(agent)
            }) {
                return entry;
            }
            assert!(
                Instant::now() < deadline,
                "no {event} for {agent}: {:?}",
                self.log()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn run(&self, agent: &str, prompt: &str, key: &str) -> (u16, Json) {
        let body = format!(r#"{{"prompt":"{prompt}","bot_id":"{agent}"}}"#);
        let (status, _, json) = self.call("POST", "/v1/runs", Some(key), &body);
        (status, json)
    }

    pub fn wait_run(&self, run_id: &str, wanted: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let (_, _, run) = self.call("GET", &format!("/v1/runs/{run_id}"), None, "");
            if run.get("state").and_then(Json::as_str) == Some(wanted) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "run {run_id} never reached {wanted}: {run}"
            );
            std::thread::sleep(Duration::from_millis(20));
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

pub fn raw_call(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    extra: &str,
    body: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let auth = token
        .map(|token| format!("Authorization: Bearer {token}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    (status, head.to_string(), body.to_string())
}

pub fn agent_body(id: &str, workspace: &Path) -> String {
    format!(
        r#"{{"id":"{id}","name":"Mail","face":"robot","job_description":"Sorts mail","persona":"Be brief.","tools":["file_read"],"workspace":"{}","schedule":{{"kind":"manual"}}}}"#,
        workspace.display()
    )
}

pub fn proxy_uri(app_data: &Path, agent: &str) -> String {
    let text = std::fs::read_to_string(app_data.join("zeroclaw/config.toml")).expect("config");
    let alias = format!("[providers.models.custom.hutch_{}]", hex(agent));
    let section = text.split(&alias).nth(1).expect("agent provider section");
    let line = section
        .lines()
        .find(|line| line.starts_with("uri = "))
        .expect("uri");
    line.trim_start_matches("uri = ")
        .trim_matches('"')
        .to_string()
}

pub fn hex(value: &str) -> String {
    value.bytes().map(|byte| format!("{byte:02x}")).collect()
}

impl Harness {
    pub fn port_proxy(&self, app_data: &Path) -> u16 {
        let uri = proxy_uri(app_data, "default");
        uri.trim_start_matches("http://127.0.0.1:")
            .split('/')
            .next()
            .and_then(|port| port.parse().ok())
            .expect("proxy port")
    }
}
