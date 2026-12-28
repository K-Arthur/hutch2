#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::types::{ProviderKind, Tier};
use hutch_daemon::provider::{IntentCheckerChoice, write_provider_record, write_router_config};

use crate::base_support::write_policy;
use crate::provider_support::{
    MemoryCredentials, MockResponse, MockServer, chat_body, default_rules, error_body, model,
    provider_record, router_config,
};

pub const TOKEN: &str = "intent-checker-test-token-0123456789";
pub const ACTING_PROVIDER: &str = "openrouter";
pub const CHECKER_PROVIDER: &str = "checker";
pub const CHECKER_MODEL: &str = "cheap-checker";
const CHECKER_SECRET_REF: &str = "env:HUTCH_CHECKER_TEST";

pub const SCRIPT: &str = r#"#!/usr/bin/env python3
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
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "working"}}}})
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": "call-1", "name": __TOOL__, "title": "Action", "rawInput": __RAW__, "status": "pending", "kind": "execute", "content": [{"type": "content", "content": {"type": "text", "text": __SUMMARY__}}]}}})
        perm_id = "perm-1"
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"optionId": "allow-once", "kind": "allow_once"}, {"optionId": "allow-always", "kind": "allow_always"}, {"optionId": "reject-once", "kind": "reject_once"}], "toolCall": {"toolCallId": "approval-uuid", "name": __TOOL__, "title": "Action", "kind": "execute", "status": "pending", "rawInput": __RAW__, "content": [{"type": "content", "content": {"type": "text", "text": __SUMMARY__}}]}}})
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

pub struct CheckerScript {
    pub vote: String,
    pub reason: String,
    pub fail_status: Option<u16>,
}

pub fn start_checker(vote: &str, reason: &str) -> (MockServer, Arc<Mutex<CheckerScript>>) {
    let script = Arc::new(Mutex::new(CheckerScript {
        vote: vote.to_string(),
        reason: reason.to_string(),
        fail_status: None,
    }));
    (checker_server(Arc::clone(&script)), script)
}

fn checker_server(script: Arc<Mutex<CheckerScript>>) -> MockServer {
    MockServer::start(Arc::new(move |request| {
        let (vote, reason, fail_status) = {
            let guard = script.lock().expect("script");
            (guard.vote.clone(), guard.reason.clone(), guard.fail_status)
        };
        if let Some(status) = fail_status {
            return MockResponse::status(status, error_body("scripted checker outage"));
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or(CHECKER_MODEL);
        let content = format!("{{\"vote\":\"{}\",\"reason\":\"{}\"}}", vote, reason);
        MockResponse::json(chat_body(
            "gen-checker-1",
            model,
            None,
            &content,
            100,
            10,
            0,
            None,
        ))
    }))
}

pub fn prepare_app(app_data: &Path, workspace: &Path, server_url: &str) -> Arc<MemoryCredentials> {
    write_policy(app_data, workspace, 60);
    write_providers(app_data, server_url);
    Arc::new(MemoryCredentials::new().with(CHECKER_SECRET_REF, "checker-secret"))
}

fn acting_provider() -> hutch_daemon::provider::ProviderRecord {
    provider_record(
        ACTING_PROVIDER,
        ProviderKind::OpenRouter,
        "https://openrouter.ai/api/v1",
        "env:HUTCH_ACTING_TEST",
        vec![
            model(
                "vendor/executor",
                Tier::Balanced,
                100_000,
                0.000001,
                0.000002,
                &[],
                &["none"],
            ),
            model(
                "cloud-model",
                Tier::Balanced,
                100_000,
                0.000001,
                0.000002,
                &[],
                &["none"],
            ),
            model(
                "vendor/cheap",
                Tier::Cheap,
                100_000,
                0.0000005,
                0.000001,
                &[],
                &["none"],
            ),
        ],
    )
}

fn checker_provider(server_url: &str) -> hutch_daemon::provider::ProviderRecord {
    provider_record(
        CHECKER_PROVIDER,
        ProviderKind::OpenAi,
        &format!("{}/v1", server_url),
        CHECKER_SECRET_REF,
        vec![model(
            CHECKER_MODEL,
            Tier::Cheap,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    )
}

fn write_providers(app_data: &Path, server_url: &str) {
    write_provider_record(app_data, &acting_provider()).expect("acting provider");
    write_provider_record(app_data, &checker_provider(server_url)).expect("checker provider");
    let mut router = router_config(
        &[ACTING_PROVIDER, CHECKER_PROVIDER],
        default_rules(),
        BTreeMap::new(),
    );
    router.intent_checker = Some(IntentCheckerChoice {
        provider: CHECKER_PROVIDER.to_string(),
        model: CHECKER_MODEL.to_string(),
    });
    write_router_config(app_data, &router).expect("router");
}

pub fn write_bot_config(app_data: &Path, id: &str, job_description: &str) {
    std::fs::create_dir_all(app_data.join("workspace")).expect("agent workspace");
    let directory = app_data.join("bots");
    std::fs::create_dir_all(&directory).expect("bots dir");
    let config = Json::object(vec![
        ("schema_version", Json::string("1.0.0")),
        ("id", Json::string(id)),
        ("name", Json::string(format!("Bot {id}"))),
        ("face", Json::string("resident-test")),
        ("job_description", Json::string(job_description)),
        ("persona", Json::string("TEST-PERSONA")),
        (
            "tools",
            Json::Array(vec![Json::string("shell"), Json::string("http_request")]),
        ),
        ("workspace", Json::string("workspace")),
        (
            "schedule",
            Json::object(vec![
                ("kind", Json::string("cron")),
                ("expression", Json::string("* * * * *")),
                ("timezone", Json::string("America/Vancouver")),
            ]),
        ),
        ("triggers", Json::Array(vec![])),
        (
            "memory",
            Json::object(vec![("shared_with", Json::Array(vec![]))]),
        ),
    ]);
    std::fs::write(directory.join(format!("{id}.json")), config.to_string()).expect("write bot");
}

pub fn call(port: u16, method: &str, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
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

pub fn records_with<'a>(records: &'a [Json], source: &str, reason: &str) -> Vec<&'a Json> {
    records
        .iter()
        .filter(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some(source)
                && record.get("reason").and_then(Json::as_str) == Some(reason)
        })
        .collect()
}

pub fn events_of<'a>(records: &'a [Json], kind: &str) -> Vec<&'a Json> {
    records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some(kind))
        .collect()
}

pub fn payload(record: &Json) -> &Json {
    record.get("payload").expect("payload")
}

pub fn nested<'a>(value: &'a Json, path: &[&str]) -> &'a Json {
    let mut current = value;
    for key in path {
        current = current.get(key).unwrap_or(&Json::Null);
    }
    current
}

pub fn policy_decision<'a>(records: &'a [Json], run_id: &str) -> &'a Json {
    records
        .iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("type").and_then(Json::as_str) == Some("policy.decision")
        })
        .map(payload)
        .map(|payload| payload.get("decision").unwrap_or(&Json::Null))
        .expect("policy.decision")
}

pub fn checker_user_payload(request: &crate::provider_support::MockRequest) -> Json {
    let body = request.json();
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let user = messages
        .iter()
        .find(|message| message.get("role").and_then(Json::as_str) == Some("user"))
        .expect("user message");
    let content = user
        .get("content")
        .and_then(Json::as_str)
        .expect("user content");
    json::parse(content).expect("checker user payload json")
}

pub fn thread_rule_body(recipient: &str, expiry: &str) -> String {
    format!(
        r#"{{"action_class":"send","scope_kind":"sender","scope_value":"{recipient}","expires_at":"{expiry}","max_uses":3,"send_exception":{{"thread_id":"thread-1","user_participated":true,"same_recipients":true,"attachment_count":0,"recipients":["{recipient}"]}}}}"#
    )
}
