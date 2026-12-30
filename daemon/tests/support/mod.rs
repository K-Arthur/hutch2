#![allow(dead_code)]

pub mod coding_real;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use hutch_daemon::sha256;
use hutch_daemon::supervisor::{Pin, SupervisorConfig};

pub const FAKE_ACP: &str = r#"#!/usr/bin/env python3
import json
import os
import sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    request_id = message.get("id")
    method = message.get("method")
    if method == "initialize":
        print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}}), flush=True)
    elif method == "session/new":
        session = "sess-%d-%s" % (os.getpid(), request_id)
        print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}}), flush=True)
    elif method == "session/stop":
        print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}}), flush=True)
"#;

pub const SILENT_ACP: &str = r#"#!/usr/bin/env python3
import sys

for line in sys.stdin:
    pass
"#;

pub const STDERR_ACP: &str = r#"#!/usr/bin/env python3
import sys

print("boom: cannot start the agent", file=sys.stderr, flush=True)
sys.exit(3)
"#;

pub const ONE_INIT_ACP: &str = r#"#!/usr/bin/env python3
import json
import sys

answered = False
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    if message.get("method") == "initialize" and not answered:
        answered = True
        print(json.dumps({"jsonrpc": "2.0", "id": message.get("id"), "result": {}}), flush=True)
"#;

pub const STREAM_ACP: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

session = None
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
        sid = message.get("params", {}).get("sessionId", session)
        def update(body):
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": body}})
        update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Hello "}})
        update({"sessionUpdate": "tool_call", "toolCallId": "call-1", "name": "shell", "title": "echo hi", "rawInput": {}, "status": "pending", "kind": "execute"})
        update({"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "in_progress", "rawInput": {"command": "echo hi"}})
        update({"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "completed", "name": "shell", "rawOutput": "hi"})
        update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "world"}})
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": "Hello world"}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

pub const CANCEL_ACP: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

session = None
prompt_id = None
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
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "The lamp"}}}})
    elif method == "session/cancel":
        sid = message.get("params", {}).get("sessionId", session)
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "name": "turn-cancelled", "kind": "think", "status": "completed", "title": "turn-cancelled", "toolCallId": "turn-cancelled-" + str(sid), "content": [{"type": "content", "content": {"type": "text", "text": "[turn cancelled via client]"}}]}}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled", "content": "The lamp\n\n[turn cancelled via client]"}})
            prompt_id = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

pub const PERMISSION_ACP: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

session = None
prompt_id = None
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
        emit({"jsonrpc": "2.0", "id": "zc-out-0", "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"}, {"optionId": "reject-once"}], "toolCall": {"toolCallId": "approval-uuid", "name": "shell", "title": "Approve shell?", "kind": "execute", "status": "pending", "rawInput": {"tool": "shell"}, "content": [{"type": "content", "content": {"type": "text", "text": "command: echo hi"}}]}}})
    elif method == "session/cancel":
        sid = message.get("params", {}).get("sessionId", session)
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled", "content": "stopped"}})
            prompt_id = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

pub struct TestDir {
    path: PathBuf,
}

static NEXT_DIR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl TestDir {
    pub fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock before epoch")
            .as_nanos();
        // The clock alone is not unique: tests start on parallel threads, and two
        // asking for the same name in the same instant would share one folder.
        let sequence = NEXT_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hutch-s1-3-{name}-{}-{nanos}-{sequence}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create test dir");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn app_data(&self) -> PathBuf {
        self.path.join("app-data")
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub fn write_fake(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write fake binary");
    make_executable(&path);
    path
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)
        .expect("fake metadata")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).expect("chmod fake binary");
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) {}

pub fn pin_for(path: &Path, version: &str, commit: &str) -> Pin {
    let size = std::fs::metadata(path).expect("pin metadata").len();
    let digest = sha256::sha256_file(path).expect("hash pin file");
    Pin::new(version, commit, size, &digest).expect("valid pin")
}

pub fn write_policy(app_data: &Path, workspace: &Path, ttl: u32) {
    std::fs::create_dir_all(workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let policy = format!(
        r#"{{
          "policy_version": "1.1.0",
          "workspace": "{}",
          "park_ttl_seconds": {ttl},
          "barred_classes": ["sign"],
          "allowlists": {{
            "paths": [{{"id": "ws", "value": "{}", "auto_allow": false}}],
            "commands": [
              {{"id": "rm", "value": "rm", "auto_allow": false}},
              {{"id": "echo", "value": "echo", "auto_allow": false}}
            ],
            "domains": [{{"id": "loopback", "value": "127.0.0.1", "private": true, "auto_allow": false}}]
          }},
          "caps": {{}},
          "profile_by_bot": {{}}
        }}"#,
        workspace.display(),
        workspace.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy file");
}

pub fn config(
    app_data: PathBuf,
    binary: Option<PathBuf>,
    pin: Pin,
    start_timeout: Duration,
) -> SupervisorConfig {
    let mut config = SupervisorConfig::new(app_data);
    config.binary = binary;
    config.pin = pin;
    config.start_timeout = start_timeout;
    config.health_interval = Duration::from_secs(30);
    config.health_timeout = Duration::from_millis(300);
    config.stop_grace = Duration::from_millis(500);
    config.restart_backoff = Duration::from_millis(50);
    config.max_restarts = 2;
    config
}

pub fn wait_until(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    predicate()
}

#[cfg(unix)]
pub fn kill_child(pid: u32) {
    let status = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .expect("run kill");
    assert!(status.success(), "kill -9 {pid} failed");
}

/// Writes an agent config whose workspace is `workspace` (created if
/// missing). A general run is refused for an agent with no config or no
/// workspace, so harnesses that post runs for an agent id create it first,
/// usually with the policy workspace so path decisions stay the same.
pub fn write_agent(app_data: &Path, id: &str, workspace: &Path) -> PathBuf {
    write_agent_with_tools(app_data, id, workspace, &[])
}

/// Writes an agent config whose browser may open `site` under `policy.json`.
pub fn write_agent_with_site(app_data: &Path, id: &str, site: &str) {
    let workspace = app_data.join("workspace");
    write_agent_with_tools(app_data, id, &workspace, &["hutch.computer_open"]);
    let site = Json::object(vec![
        ("value", Json::string(site)),
        ("include_subdomains", Json::from(false)),
        ("added_at", Json::string("2026-12-20T00:00:00Z")),
    ]);
    let patch = Json::object(vec![("allowed_domains", Json::Array(vec![site]))]);
    hutch_daemon::bots::patch_from_json(app_data, id, &patch).expect("agent site");
}

/// As [`write_agent`], granting the named tools.
pub fn write_agent_with_tools(
    app_data: &Path,
    id: &str,
    workspace: &Path,
    tools: &[&str],
) -> PathBuf {
    use hutch_daemon::bots::config::{BotConfig, MemoryConfig, Schedule, save};
    let workspace = workspace.to_path_buf();
    std::fs::create_dir_all(&workspace).expect("agent workspace");
    let config = BotConfig {
        id: id.to_string(),
        name: id.to_string(),
        face: "robot".to_string(),
        job_description: format!("test agent {id}"),
        persona: String::new(),
        tools: tools.iter().map(|tool| tool.to_string()).collect(),
        workspace: workspace.to_string_lossy().to_string(),
        schedule: Schedule::Manual,
        triggers: Vec::new(),
        memory: MemoryConfig::default(),
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: Vec::new(),
    };
    save(app_data, &config).expect("save agent");
    workspace
}

/// Writes a valid agent config so policy scope tests exercise a known bot.
pub fn write_bot_config(app_data: &Path, id: &str, workspace: &Path, tools: &[&str]) {
    std::fs::create_dir_all(app_data.join("bots")).expect("bots dir");
    let list = |items: &[&str]| Json::Array(items.iter().map(|item| Json::string(*item)).collect());
    let bot = Json::object(vec![
        ("schema_version", Json::string("1.0.0")),
        ("id", Json::string(id)),
        ("name", Json::string(format!("Bot {id}"))),
        ("face", Json::string("robot")),
        ("job_description", Json::string("test")),
        ("persona", Json::string("test")),
        ("tools", list(tools)),
        ("workspace", Json::string(workspace.to_string_lossy())),
        (
            "schedule",
            Json::object(vec![("kind", Json::string("manual"))]),
        ),
        ("triggers", Json::Array(Vec::new())),
        (
            "memory",
            Json::object(vec![("shared_with", Json::Array(Vec::new()))]),
        ),
    ]);
    let path = app_data.join("bots").join(format!("{id}.json"));
    std::fs::write(path, bot.to_string()).expect("write bot");
}
