use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ed25519_dalek::{Signer, SigningKey};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::types::{ProviderKind, Tier};
use hutch_daemon::provider::{write_provider_record, write_router_config};
use hutch_daemon::push::canonical_approval_message;
use hutch_daemon::supervisor::{Pin, SupervisorConfig};

use crate::provider::{
    MemoryCredentials, default_rules, local_model, model, provider_record, router_config,
};
use crate::support::{TestDir, config};
use crate::transport::FakeTransport;

pub const TOKEN: &str = "push-proof-token-0123456789";
pub const CREDENTIAL_REF: &str = "keychain:hutch/fcm";
const TOKEN_URI: &str = "https://oauth2.googleapis.com/token";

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
        update = lambda body: emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": body}})
        update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "working"}})
        update({"sessionUpdate": "tool_call", "toolCallId": "call-1", "name": "shell", "title": "Action", "rawInput": {"tool": "shell", "command": "rm -f disposable.txt"}, "status": "pending", "kind": "execute", "content": [{"type": "content", "content": {"type": "text", "text": "command: rm -f disposable.txt"}}]})
        perm_id = "perm-1"
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"kind": "allow_once", "optionId": "allow-once"}, {"kind": "reject_once", "optionId": "reject-once"}], "toolCall": {"toolCallId": "approval-source-1", "name": "shell", "title": "Approve shell?", "kind": "execute", "status": "pending", "rawInput": {"tool": "shell", "command": "rm -f disposable.txt"}, "content": [{"type": "content", "content": {"type": "text", "text": "command: rm -f disposable.txt"}}]}}})
    elif method == "session/cancel":
        sid = message.get("params", {}).get("sessionId", session)
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled", "content": ""}})
            prompt_id = None
    elif method is None and request_id == perm_id:
        outcome = (message.get("result") or {}).get("outcome", {}).get("optionId")
        status = "completed" if outcome == "allow-once" else "failed"
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": status, "name": "shell", "rawOutput": "ok"}}})
        perm_id = None
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": session, "stopReason": "end_turn", "content": "done"}})
            prompt_id = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

pub fn settings(
    dir: &TestDir,
    binary: &Path,
    pin: &Pin,
    transport: Arc<FakeTransport>,
) -> SupervisorConfig {
    let mut settings = config(
        dir.app_data(),
        Some(binary.to_path_buf()),
        pin.clone(),
        Duration::from_secs(2),
    );
    let credentials =
        MemoryCredentials::new().with(CREDENTIAL_REF, service_account_json().as_str());
    settings.credential_store = Some(Arc::new(credentials));
    settings.http_transport = Some(transport);
    settings.push_credential_reference = Some(CREDENTIAL_REF.to_string());
    settings
}

fn service_account_json() -> String {
    static ACCOUNT: OnceLock<String> = OnceLock::new();
    ACCOUNT
        .get_or_init(|| {
            let key = test_private_key();
            Json::object(vec![
                ("project_id", Json::string("hutch-test")),
                (
                    "client_email",
                    Json::string("push@hutch-test.iam.gserviceaccount.com"),
                ),
                ("private_key", Json::string(&key)),
                ("token_uri", Json::string(TOKEN_URI)),
            ])
            .to_string()
        })
        .clone()
}

fn test_private_key() -> String {
    let output = std::process::Command::new("openssl")
        .args([
            "genpkey",
            "-algorithm",
            "RSA",
            "-pkeyopt",
            "rsa_keygen_bits:2048",
        ])
        .output()
        .expect("openssl is required to generate the test signing key");
    assert!(
        output.status.success(),
        "openssl key generation failed with status {}",
        output.status
    );
    let key = String::from_utf8(output.stdout).expect("PEM is UTF-8");
    assert!(key.contains("BEGIN PRIVATE KEY"));
    key
}

pub fn write_providers(app_data: &Path) {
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

pub fn call(
    port: u16,
    method: &str,
    path: &str,
    key: Option<&str>,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, Json) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let key = key
        .map(|key| format!("Idempotency-Key: {key}\r\n"))
        .unwrap_or_default();
    let extra = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect::<String>();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\n{key}{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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

pub fn hex(value: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(value.len() * 2);
    for byte in value {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn signed_headers(
    device_id: &str,
    signing: &SigningKey,
    approval_id: &str,
    decision: &str,
    timestamp: &str,
    nonce: &str,
) -> Vec<(String, String)> {
    let message = canonical_approval_message(approval_id, decision, device_id, timestamp, nonce);
    let signature = hex(&signing.sign(message.as_bytes()).to_bytes());
    vec![
        ("X-Hutch-Device-Id".to_string(), device_id.to_string()),
        ("X-Hutch-Timestamp".to_string(), timestamp.to_string()),
        ("X-Hutch-Nonce".to_string(), nonce.to_string()),
        ("X-Hutch-Signature".to_string(), signature),
    ]
}

pub fn nonce_counter() -> u64 {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    time ^ (COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst) * 0x9e37_79b9)
}

pub fn now_millis() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().to_string())
        .unwrap_or_else(|_| "0".to_string())
}
