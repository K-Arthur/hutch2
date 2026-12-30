//! Multi-step routines: waits, typed page-change conditions, notify delivery
//! and failure alerts on the one existing scheduler.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hutch_daemon::json::Json;

use crate::harness::{Harness, manual_schedule, response_json};
use crate::routines::{QUIET_ACP, create, field, firings, routine_body, settle};
use crate::support;

const ALWAYS_FAIL_ACP: &str = r#"#!/usr/bin/env python3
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
        emit({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32000, "message": "provider unavailable"}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

const FAIL_THEN_WORK_ACP: &str = r#"#!/usr/bin/env python3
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
        if prompts == 1:
            emit({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32000, "message": "provider unavailable"}})
        else:
            emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "sess-1", "stopReason": "end_turn", "content": "done"}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

fn setup(name: &str, script: &str) -> Harness {
    let harness = Harness::new(name, script, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha's job");
    harness
}

fn run_now(harness: &Harness, id: &str, key: &str) {
    let (status, body) = harness.post(&format!("/v1/routines/{id}/run"), Some(key), "{}");
    assert_eq!(status, 202, "{body}");
}

fn steps_body() -> Json {
    Json::Array(vec![
        Json::object(vec![
            ("kind", Json::string("agent_turn")),
            ("instruction", Json::string("ROUTINE digest")),
        ]),
        Json::object(vec![
            ("kind", Json::string("wait")),
            ("seconds", Json::from(600u32)),
        ]),
        Json::object(vec![("kind", Json::string("notify"))]),
    ])
}

#[test]
fn wait_notify_delivers_to_the_conversation_and_feed_before_succeeding() {
    let harness = setup("routine-wait-notify", QUIET_ACP);
    let body = routine_body("digest", manual_schedule(), vec![("steps", steps_body())]);
    create(&harness, &body, "routine-wait-create");
    run_now(&harness, "digest", "routine-wait-run-1");
    let waiting = support::wait_until(Duration::from_secs(10), || {
        harness.tick("2030-01-01T10:00:30Z");
        let firing = firings(&harness, "digest")
            .into_iter()
            .next()
            .unwrap_or(Json::Null);
        firing
            .get("steps")
            .and_then(Json::as_array)
            .and_then(|steps| steps.get(1))
            .and_then(|step| field(step, "status"))
            == Some("waiting")
    });
    assert!(waiting, "the wait step never became waiting");
    let firing = firings(&harness, "digest")
        .into_iter()
        .next()
        .expect("firing");
    assert_eq!(field(&firing, "completion_status"), Some("pending"));
    harness.tick("2030-01-01T10:05:00Z");
    assert_eq!(
        firings(&harness, "digest")
            .into_iter()
            .next()
            .and_then(|item| item
                .get("steps")
                .and_then(Json::as_array)
                .and_then(|s| s.get(2))
                .cloned())
            .and_then(|step| field(&step, "status").map(str::to_string)),
        Some("queued".to_string()),
        "notify must not run before the wait finishes"
    );
    harness.tick("2030-01-01T10:10:30Z");
    let done = settle(&harness, "digest", "2030-01-01T10:10:30Z", "succeeded");
    let steps = done.get("steps").and_then(Json::as_array).expect("steps");
    let statuses: Vec<&str> = steps
        .iter()
        .filter_map(|step| field(step, "status"))
        .collect();
    assert_eq!(statuses, ["done", "done", "done"], "{done}");
    assert_delivered(&harness);
}

fn assert_delivered(harness: &Harness) {
    let records = harness.open_store().records().expect("records");
    let notice = records.iter().find(|record| {
        record.get("type").and_then(Json::as_str) == Some("message.posted")
            && record
                .get("payload")
                .and_then(|payload| payload.get("author"))
                .and_then(|author| author.get("kind"))
                .and_then(Json::as_str)
                == Some("hutch")
    });
    assert!(
        notice.is_some(),
        "the routine conversation got no hutch notice"
    );
    let (status, body) = harness.get("/v1/routines/deliveries?target=feed&kind=notify");
    assert_eq!(status, 200, "{body}");
    let feed = response_json(&body);
    let first = feed
        .as_array()
        .and_then(|items| items.first())
        .expect("feed delivery");
    assert_eq!(field(first, "status"), Some("delivered"));
    assert_eq!(field(first, "text"), Some("done"));
    assert_eq!(field(first, "routine_id"), Some("digest"));
}

struct Page {
    body: Arc<Mutex<String>>,
    port: u16,
}

fn serve_page(body: &str) -> Page {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let shared = Arc::new(Mutex::new(body.to_string()));
    let page = Arc::clone(&shared);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer);
            let current = page.lock().map(|value| value.clone()).unwrap_or_default();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                current.len(),
                current
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    Page { body: shared, port }
}

fn condition_body(url: &str) -> Json {
    Json::Array(vec![
        Json::object(vec![
            ("kind", Json::string("condition")),
            ("check", Json::string("page_changed")),
            ("url", Json::string(url)),
        ]),
        Json::object(vec![
            ("kind", Json::string("agent_turn")),
            ("instruction", Json::string("Summarise what changed")),
        ]),
    ])
}

#[test]
fn a_page_change_condition_skips_until_the_page_changes() {
    let harness = setup("routine-condition", QUIET_ACP);
    let page = serve_page("page-one");
    let url = format!("http://127.0.0.1:{}/orders", page.port);
    let body = routine_body(
        "orders",
        manual_schedule(),
        vec![("steps", condition_body(&url))],
    );
    create(&harness, &body, "routine-condition-create");

    run_now(&harness, "orders", "routine-condition-run-1");
    let first = settle(&harness, "orders", "2030-01-01T10:00:00Z", "succeeded");
    let steps = first.get("steps").and_then(Json::as_array).expect("steps");
    assert_eq!(field(&steps[0], "status"), Some("done"));
    assert_eq!(field(&steps[0], "outcome"), Some("condition_true"));
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);

    run_now(&harness, "orders", "routine-condition-run-2");
    let second = firings(&harness, "orders")
        .into_iter()
        .next()
        .expect("second");
    assert_eq!(
        field(&second, "completion_status"),
        Some("skipped"),
        "{second}"
    );
    let steps = second.get("steps").and_then(Json::as_array).expect("steps");
    assert_eq!(field(&steps[0], "outcome"), Some("condition_false"));
    assert_eq!(field(&steps[1], "status"), Some("skipped"));
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);

    *page.body.lock().expect("body") = "page-two".to_string();
    run_now(&harness, "orders", "routine-condition-run-3");
    let third = settle(&harness, "orders", "2030-01-01T10:05:00Z", "succeeded");
    assert_eq!(field(&third, "completion_status"), Some("succeeded"));
    assert_eq!(harness.open_store().runs().expect("runs").len(), 2);
}

#[test]
fn repeated_failures_alert_once_per_cooldown_and_never_retry_a_side_effect() {
    let harness = setup("routine-alert", ALWAYS_FAIL_ACP);
    let retry = Json::object(vec![
        ("max_attempts", Json::from(1u32)),
        ("backoff_seconds", Json::Array(vec![Json::from(30u32)])),
    ]);
    let alert = Json::object(vec![
        ("after_failures", Json::from(2u32)),
        ("cooldown_seconds", Json::from(3_600u32)),
    ]);
    let body = routine_body(
        "flaky",
        manual_schedule(),
        vec![("retry", retry), ("failure_alert", alert)],
    );
    create(&harness, &body, "routine-alert-create");
    for (index, key) in ["routine-alert-run-1", "routine-alert-run-2"]
        .iter()
        .enumerate()
    {
        run_now(&harness, "flaky", key);
        let now = format!("2030-01-01T10:0{index}:00Z");
        settle(&harness, "flaky", &now, "failed");
    }
    let records = harness.open_store().records().expect("records");
    let alerts: Vec<&Json> = records
        .iter()
        .filter(|record| field(record, "reason") == Some("routine failure alert"))
        .collect();
    assert_eq!(alerts.len(), 1, "two failures trigger one alert");
    let alert_text = alerts[0]
        .get("raw")
        .and_then(|raw| field(raw, "text"))
        .unwrap_or("");
    assert!(
        alert_text.contains("failed 2 times in a row"),
        "{alert_text}"
    );
    let (status, body) = harness.get("/v1/routines/deliveries?target=feed&kind=alert");
    assert_eq!(status, 200, "{body}");
    let feed = response_json(&body);
    assert_eq!(
        feed.as_array()
            .and_then(|items| items.first())
            .and_then(|item| field(item, "target")),
        Some("feed")
    );
    run_now(&harness, "flaky", "routine-alert-run-3");
    settle(&harness, "flaky", "2030-01-01T10:05:00Z", "failed");
    let alerts_after = harness
        .open_store()
        .records()
        .expect("records")
        .iter()
        .filter(|record| field(record, "reason") == Some("routine failure alert"))
        .count();
    assert_eq!(alerts_after, 1, "the cooldown kept a second alert back");
}

fn recovered_feed(harness: &Harness) -> Vec<Json> {
    let (status, body) = harness.get("/v1/routines/deliveries?target=feed&kind=notify");
    assert_eq!(status, 200, "{body}");
    response_json(&body)
        .as_array()
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
        .into_iter()
        .filter(|item| field(item, "routine_id") == Some("recovers"))
        .collect()
}

#[test]
fn a_success_after_an_alert_says_it_is_working_again_once() {
    let harness = setup("routine-recovered", FAIL_THEN_WORK_ACP);
    let retry = Json::object(vec![
        ("max_attempts", Json::from(1u32)),
        ("backoff_seconds", Json::Array(vec![Json::from(30u32)])),
    ]);
    let alert = Json::object(vec![
        ("after_failures", Json::from(1u32)),
        ("cooldown_seconds", Json::from(3_600u32)),
    ]);
    let body = routine_body(
        "recovers",
        manual_schedule(),
        vec![("retry", retry), ("failure_alert", alert)],
    );
    create(&harness, &body, "routine-recovered-create");
    run_now(&harness, "recovers", "routine-recovered-run-1");
    settle(&harness, "recovers", "2030-01-01T10:00:00Z", "failed");
    assert!(recovered_feed(&harness).is_empty(), "nothing recovered yet");
    run_now(&harness, "recovers", "routine-recovered-run-2");
    settle(&harness, "recovers", "2030-01-01T10:05:00Z", "succeeded");
    let feed = recovered_feed(&harness);
    assert_eq!(feed.len(), 1, "one working-again notice: {feed:?}");
    let text = field(&feed[0], "text").unwrap_or("");
    assert!(text.contains("working again after 1 failed run"), "{text}");
    run_now(&harness, "recovers", "routine-recovered-run-3");
    settle(&harness, "recovers", "2030-01-01T10:10:00Z", "succeeded");
    assert_eq!(
        recovered_feed(&harness).len(),
        1,
        "delivered once per alert"
    );
}
