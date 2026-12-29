//! A routine retries only what cannot have changed anything.

use hutch_daemon::json::Json;

use crate::harness::{Harness, manual_schedule};
use crate::routines::{at_schedule, create, field, firings, routine_body, settle};

/// The first prompt fails before doing anything; later prompts succeed.
const FAIL_ONCE_ACP: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

prompts = 0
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
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "sess-%s" % request_id}})
    elif method == "session/prompt":
        prompts += 1
        sid = message.get("params", {}).get("sessionId")
        if prompts == 1:
            emit({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32000, "message": "provider unavailable"}})
        else:
            emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": "done"}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

/// Runs a shell command, then the prompt fails: the command may have done
/// something, so the result is unknown.
const RAN_THEN_FAILED_ACP: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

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
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "sess-%s" % request_id}})
    elif method == "session/prompt":
        sid = message.get("params", {}).get("sessionId")
        def update(body):
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": body}})
        update({"sessionUpdate": "tool_call", "toolCallId": "call-1", "name": "shell", "title": "touch sent.txt", "rawInput": {}, "status": "pending", "kind": "execute"})
        update({"sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "completed", "name": "shell", "rawOutput": "ok"})
        emit({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32000, "message": "connection lost"}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

fn setup(name: &str, script: &str) -> Harness {
    let harness = Harness::new(name, script, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha's job");
    harness
}

fn retry_policy() -> Json {
    Json::object(vec![
        ("max_attempts", Json::from(3u32)),
        ("backoff_seconds", Json::Array(vec![Json::from(30u32)])),
    ])
}

#[test]
fn a_failure_that_changed_nothing_is_retried_after_its_backoff() {
    let harness = setup("routine-retry", FAIL_ONCE_ACP);
    let body = routine_body(
        "flaky",
        at_schedule("2030-01-01T10:00:00Z"),
        vec![("retry", retry_policy())],
    );
    create(&harness, &body, "routine-retry-create");
    harness.tick("2030-01-01T10:00:10Z");
    let waiting = settle(&harness, "flaky", "2030-01-01T10:00:20Z", "pending");
    let retrying = crate::support::wait_until(std::time::Duration::from_secs(10), || {
        harness.tick("2030-01-01T10:00:20Z");
        let newest = firings(&harness, "flaky")
            .into_iter()
            .next()
            .unwrap_or(Json::Null);
        field(&newest, "run_status") == Some("retrying")
    });
    assert!(
        retrying,
        "the failed attempt was not set to retry: {waiting}"
    );
    harness.tick("2030-01-01T10:05:00Z");
    let done = settle(&harness, "flaky", "2030-01-01T10:05:10Z", "succeeded");
    let attempts = done
        .get("attempts")
        .and_then(Json::as_array)
        .expect("attempts");
    assert!(
        attempts
            .iter()
            .any(|attempt| attempt.get("attempt").and_then(Json::as_u32) == Some(2)),
        "{done}"
    );
    assert_eq!(
        firings(&harness, "flaky").len(),
        1,
        "a retry is the same firing"
    );
    assert_eq!(harness.open_store().runs().expect("runs").len(), 2);
}

#[test]
fn a_failure_after_a_tool_ran_is_unknown_and_never_retried() {
    let harness = setup("routine-unknown", RAN_THEN_FAILED_ACP);
    let body = routine_body(
        "sender",
        at_schedule("2030-01-01T10:00:00Z"),
        vec![("retry", retry_policy())],
    );
    create(&harness, &body, "routine-unknown-create");
    harness.tick("2030-01-01T10:00:10Z");
    let firing = settle(&harness, "sender", "2030-01-01T10:00:20Z", "unknown");
    assert_eq!(field(&firing, "run_status"), Some("fired"));
    harness.tick("2030-01-01T11:00:00Z");
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
    let has_retry = harness
        .open_store()
        .records()
        .expect("records")
        .iter()
        .any(|record| field(record, "reason") == Some("routine retry scheduled"));
    assert!(!has_retry);
}

#[test]
fn an_attempt_cut_off_by_a_restart_reads_interrupted_and_is_not_retried() {
    let mut harness = setup("routine-interrupted", FAIL_ONCE_ACP);
    let body = routine_body("cut", manual_schedule(), vec![("retry", retry_policy())]);
    create(&harness, &body, "routine-interrupted-create");
    let attempt = Json::object(vec![
        ("routine_id", Json::string("cut")),
        ("bot_id", Json::string("alpha")),
        ("fingerprint", Json::string("manual")),
        ("firing", Json::string("routine:cut-crash")),
        ("firing_id", Json::string("routine:cut-crash")),
        ("attempt", Json::from(1u32)),
        ("scheduled_for", Json::string("2030-01-01T10:00:00Z")),
        ("status", Json::string("starting")),
    ]);
    harness
        .open_store()
        .append_session_unmapped("scheduler", "hutch:scheduler", "routine attempt", attempt)
        .expect("append attempt");
    harness.restart();
    harness.tick("2030-01-01T10:10:00Z");
    let firing = firings(&harness, "cut").into_iter().next().expect("firing");
    assert_eq!(field(&firing, "run_status"), Some("interrupted"));
    assert_eq!(field(&firing, "completion_status"), Some("unknown"));
    harness.tick("2030-01-01T11:00:00Z");
    assert!(harness.open_store().runs().expect("runs").is_empty());
}
