#[path = "support/mod.rs"]
mod support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::store::RunDetail;
use hutch_daemon::supervisor::Supervisor;

use support::{TestDir, config, pin_for, write_fake};

const TOKEN: &str = "coalesce-token-0123456789";

const BURST_ACP: &str = r#"#!/usr/bin/env python3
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
        for index in range(500):
            update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "tok%d " % index}})
        update({"sessionUpdate": "tool_call", "toolCallId": "call-1", "name": "shell", "title": "echo hi", "rawInput": {}, "status": "pending", "kind": "execute"})
        update({"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "in_progress", "rawInput": {"command": "echo hi"}})
        update({"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "completed", "name": "shell", "rawOutput": "hi"})
        for index in range(200):
            update({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "t%d " % index}})
        content = "".join("tok%d " % index for index in range(500))
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": content}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

fn post_run(port: u16, key: &str) -> String {
    let body = r#"{"prompt":"burst","bot_id":"default"}"#;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let request = format!(
        "POST /v1/runs HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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

fn wait_terminal(channel: &Channel, run_id: &str) -> RunDetail {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let detail = channel
            .store()
            .expect("store")
            .run(run_id)
            .expect("detail")
            .expect("run");
        if detail.run.terminal {
            return detail;
        }
        assert!(Instant::now() < deadline, "run never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn update_kind(record: &Json) -> Option<&str> {
    record
        .get("raw")
        .and_then(|raw| raw.get("params"))
        .and_then(|params| params.get("update"))
        .and_then(|update| update.get("sessionUpdate"))
        .and_then(Json::as_str)
}

fn message_text(detail: &RunDetail, kind: &str) -> String {
    detail
        .unmapped
        .iter()
        .filter(|record| update_kind(record) == Some(kind))
        .filter_map(|record| {
            record
                .get("raw")
                .and_then(|raw| raw.get("params"))
                .and_then(|params| params.get("update"))
                .and_then(|update| update.get("content"))
                .and_then(|content| content.get("text"))
                .and_then(Json::as_str)
        })
        .collect()
}

fn assert_events(detail: &RunDetail, expected: &str) {
    let ended = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("run.ended"))
        .expect("run.ended");
    assert_eq!(
        ended
            .get("payload")
            .and_then(|payload| payload.get("content"))
            .and_then(Json::as_str),
        Some(expected)
    );
    let proposed = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("tool.proposed"))
        .expect("tool.proposed");
    assert_eq!(
        proposed
            .get("payload")
            .and_then(|payload| payload.get("raw_input"))
            .and_then(|input| input.get("command"))
            .and_then(Json::as_str),
        Some("echo hi")
    );
}

#[test]
fn streaming_chunks_and_tool_progress_are_coalesced_without_loss() {
    let dir = TestDir::new("coalesce");
    support::write_policy(&dir.app_data(), &dir.path().join("workspace"), 60);
    let fake = write_fake(dir.path(), "acp", BURST_ACP);
    let pin = pin_for(&fake, "0.9.0", "coalesce");
    let settings = config(dir.app_data(), Some(fake), pin, Duration::from_secs(2));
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
    let started = Instant::now();
    let run_id = post_run(channel.port(), "coalesce-run-1");
    let detail = wait_terminal(&channel, &run_id);
    let elapsed = started.elapsed();
    channel.shutdown();
    channel.wait();
    assert_eq!(detail.run.state, "completed");
    // Each pending stream may flush once per 50 ms window plus its boundaries.
    // Allow scheduler stalls without giving up the bound against token spam.
    let windows = (elapsed.as_millis() / 50) as usize + 1;
    assert!(
        detail.unmapped.len() <= 4 + 2 * windows,
        "chunk spam survived coalescing: {} records in {} ms",
        detail.unmapped.len(),
        elapsed.as_millis()
    );
    let expected: String = (0..500).map(|index| format!("tok{index} ")).collect();
    assert_eq!(message_text(&detail, "agent_message_chunk"), expected);
    assert_events(&detail, &expected);
    assert!(detail.unmapped.iter().all(|record| {
        matches!(
            update_kind(record),
            Some("agent_message_chunk" | "agent_thought_chunk")
        )
    }));
}
