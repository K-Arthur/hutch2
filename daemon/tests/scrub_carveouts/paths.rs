use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::http::{HttpRequest, HttpTransport};
use hutch_daemon::provider::proxy::{ProxyAttribution, ProxyServer};
use hutch_daemon::provider::{
    ProviderKind, SystemHttp, Tier, write_provider_record, write_router_config,
};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::Supervisor;

use crate::provider::{
    MockResponse, MockServer, chat_body, default_rules, model, open_store, provider_record,
    router_config, write_policy,
};
use crate::scrub::{REF, SECRET, credentials, start_run};
use crate::support::{TestDir, config, pin_for, write_fake};

fn proxy_fixture(name: &str) -> (TestDir, Arc<Store>, MockServer, ProxyServer, String) {
    let server = MockServer::start(Arc::new(|_request| {
        MockResponse::json(chat_body(
            "gen-1",
            "cloud-model",
            None,
            "DONE",
            10,
            5,
            0,
            None,
        ))
    }));
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    write_policy(&app_data, &app_data.join("workspace"), "{}");
    let provider = provider_record(
        "test",
        ProviderKind::OpenAi,
        &format!("{}/v1", server.url()),
        REF,
        vec![model(
            "cloud-model",
            Tier::Balanced,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    write_provider_record(&app_data, &provider).expect("provider");
    write_router_config(
        &app_data,
        &router_config(&["test"], default_rules(), BTreeMap::new()),
    )
    .expect("router");
    let store = open_store(&app_data);
    start_run(&store, "run-proxy");
    let attribution = Arc::new(ProxyAttribution::new());
    attribution.set("run-proxy", "default");
    let token = attribution
        .mint(hutch_daemon::provider::proxy::Principal::Agent(
            "default".to_string(),
        ))
        .expect("proxy token");
    let proxy = ProxyServer::start(
        app_data.clone(),
        Arc::clone(&store),
        Arc::new(SystemHttp),
        credentials(),
        attribution,
        None,
    )
    .expect("proxy");
    (dir, store, server, proxy, token)
}

#[test]
fn proxied_request_redacts_tool_result_before_the_model() {
    let (_dir, store, server, proxy, token) = proxy_fixture("scrub-proxy");
    let body = Json::object(vec![
        ("model", Json::string("cloud-model")),
        ("stream", Json::from(false)),
        (
            "messages",
            Json::Array(vec![
                Json::object(vec![
                    ("role", Json::string("system")),
                    ("content", Json::string("You are a test agent.")),
                ]),
                Json::object(vec![
                    ("role", Json::string("user")),
                    ("content", Json::string("continue")),
                ]),
                Json::object(vec![
                    ("role", Json::string("tool")),
                    ("tool_call_id", Json::string("call-1")),
                    (
                        "content",
                        Json::string(format!("tool returned {SECRET} ok")),
                    ),
                ]),
            ]),
        ),
    ]);
    let request = HttpRequest {
        method: "POST".to_string(),
        url: format!("{}/chat/completions", proxy.base_url()),
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Authorization".to_string(), format!("Bearer {token}")),
        ],
        body: Some(body.to_string()),
    };
    let response = SystemHttp.send(&request).expect("proxy call");
    assert_eq!(response.status, 200, "{}", response.body);
    let upstream = server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat request");
    assert!(
        !upstream.body.contains(SECRET),
        "model body leaked secret: {}",
        upstream.body
    );
    assert!(upstream.body.contains("[redacted]"), "{}", upstream.body);
    assert!(!store.records().expect("records").is_empty());
    let records = Json::Array(store.records().expect("records")).to_string();
    assert!(!records.contains(SECRET), "{records}");
}

const INGEST_SCRIPT: &str = r#"#!/usr/bin/env python3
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
        update({"sessionUpdate": "tool_call", "toolCallId": "call-1", "name": "read_file", "title": "Read", "rawInput": {"tool": "read_file", "path": "notes.txt"}, "status": "pending", "kind": "read"})
        update({"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "completed", "name": "read_file", "rawOutput": "LEAK-SECRET-VALUE"})
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": "done"}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

fn post_run(port: u16, token: &str) -> String {
    let body = r#"{"prompt":"read notes","bot_id":"default"}"#;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let request = format!(
        "POST /v1/runs HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nIdempotency-Key: scrub-ingest-0001\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    json::parse(&body)
        .expect("run json")
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string()
}

fn wait_terminal(store: &Store, run_id: &str) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if store
            .run(run_id)
            .ok()
            .flatten()
            .is_some_and(|detail| detail.run.terminal)
        {
            return;
        }
        assert!(Instant::now() < deadline, "run did not finish");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn write_ingest_fixture(app_data: &std::path::Path) {
    crate::support::write_policy(app_data, &app_data.join("workspace"), 60);
    let provider = provider_record(
        "test",
        ProviderKind::OpenAi,
        "http://127.0.0.1:9/v1",
        REF,
        vec![model(
            "gpt-test",
            Tier::Balanced,
            8000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    write_provider_record(app_data, &provider).expect("provider");
    write_router_config(
        app_data,
        &router_config(&["test"], default_rules(), BTreeMap::new()),
    )
    .expect("router");
}

fn start_ingest_channel(dir: &TestDir) -> Channel {
    let script = INGEST_SCRIPT.replace("LEAK-SECRET-VALUE", SECRET);
    let binary = write_fake(dir.path(), "acp", &script);
    let pin = pin_for(&binary, "0.9.1", "scrub-ingest");
    let mut settings = config(dir.app_data(), Some(binary), pin, Duration::from_secs(2));
    settings.credential_store = Some(credentials());
    let mut supervisor = Supervisor::new(settings).expect("supervisor");
    supervisor.start().expect("start");
    Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: "scrub-ingest-token-0123456789".to_string(),
            provider: "test".to_string(),
            model: "gpt-test".to_string(),
        },
    )
    .expect("channel")
}

fn assert_ingest_redacted(store: &Store) {
    let records = store.records().expect("records");
    let text = Json::Array(records.clone()).to_string();
    assert!(!text.contains(SECRET), "store leaked secret: {text}");
    let executed = records
        .iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("tool.executed"))
        .expect("tool.executed");
    assert_eq!(
        executed
            .get("payload")
            .and_then(|payload| payload.get("result"))
            .and_then(|result| result.get("output"))
            .and_then(Json::as_str),
        Some("[redacted]")
    );
}

#[test]
fn acp_tool_result_is_scrubbed_before_the_record() {
    let dir = TestDir::new("scrub-ingest");
    write_ingest_fixture(&dir.app_data());
    let channel = start_ingest_channel(&dir);
    let run_id = post_run(channel.port(), "scrub-ingest-token-0123456789");
    let store = open_store(&dir.app_data());
    wait_terminal(&store, &run_id);
    channel.shutdown();
    channel.wait();
    assert_ingest_redacted(&store);
}
