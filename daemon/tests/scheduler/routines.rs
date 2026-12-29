//! Routines fire from the scheduler's own tick and records, through
//! `/v1/routines`. Times are in 2030 so the daemon's own background tick, at
//! the real clock, never finds one due.

use std::time::Duration;

use hutch_daemon::json::Json;

use crate::harness::{Harness, cron_schedule, manual_schedule, response_json};
use crate::support;

/// Answers every prompt with text only: no tool, no side effect.
pub const QUIET_ACP: &str = r#"#!/usr/bin/env python3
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
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "done"}}}})
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": "done"}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

pub fn routine_body(id: &str, schedule: Json, extra: Vec<(&str, Json)>) -> String {
    let mut entries = vec![
        ("id", Json::string(id)),
        ("name", Json::string(format!("Routine {id}"))),
        ("agent", Json::string("alpha")),
        ("enabled", Json::from(true)),
        ("schedule", schedule),
        (
            "steps",
            Json::Array(vec![Json::object(vec![
                ("kind", Json::string("agent_turn")),
                ("instruction", Json::string(format!("ROUTINE {id}"))),
            ])]),
        ),
    ];
    for (key, value) in extra {
        entries.retain(|(name, _)| *name != key);
        entries.push((key, value));
    }
    Json::object(entries).to_string()
}

pub fn at_schedule(at: &str) -> Json {
    Json::object(vec![("kind", Json::string("at")), ("at", Json::string(at))])
}

pub fn create(harness: &Harness, body: &str, key: &str) -> Json {
    let (status, text) = harness.post("/v1/routines", Some(key), body);
    assert_eq!(status, 201, "{text}");
    response_json(&text)
}

pub fn firings(harness: &Harness, id: &str) -> Vec<Json> {
    let (status, text) = harness.get(&format!("/v1/routines/{id}/runs"));
    assert_eq!(status, 200, "{text}");
    response_json(&text)
        .as_array()
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
}

pub fn field<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Json::as_str)
}

/// Ticks at `now` until the routine's newest firing reaches `completion`.
pub fn settle(harness: &Harness, id: &str, now: &str, completion: &str) -> Json {
    let mut last = Json::Null;
    let done = support::wait_until(Duration::from_secs(10), || {
        harness.tick(now);
        last = firings(harness, id)
            .into_iter()
            .next()
            .unwrap_or(Json::Null);
        field(&last, "completion_status") == Some(completion)
    });
    assert!(done, "routine {id} never reached {completion}: {last}");
    last
}

fn setup(name: &str, script: &str) -> Harness {
    let harness = Harness::new(name, script, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha's job");
    harness
}

#[test]
fn a_routine_fires_once_at_its_time_and_its_history_shows_the_run() {
    let harness = setup("routine-at", QUIET_ACP);
    let body = routine_body("check-orders", at_schedule("2030-01-01T10:00:00Z"), vec![]);
    let created = create(&harness, &body, "routine-at-create");
    assert_eq!(
        field(&created, "next_fire_at"),
        Some("2030-01-01T10:00:00Z")
    );
    assert_eq!(field(&created, "overlap"), Some("queue_one"));
    harness.tick("2030-01-01T09:00:00Z");
    assert!(firings(&harness, "check-orders").is_empty());
    harness.tick("2030-01-01T10:00:30Z");
    let firing = settle(
        &harness,
        "check-orders",
        "2030-01-01T10:01:00Z",
        "succeeded",
    );
    assert_eq!(field(&firing, "run_status"), Some("fired"));
    assert_eq!(
        field(&firing, "scheduled_for"),
        Some("2030-01-01T10:00:00Z")
    );
    let runs = harness.open_store().runs().expect("runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].prompt, "ROUTINE check-orders");
    harness.tick("2030-01-02T10:00:00Z");
    assert_eq!(
        firings(&harness, "check-orders").len(),
        1,
        "an at routine fires once"
    );
}

#[test]
fn every_routine_catches_up_with_only_its_latest_missed_time() {
    let harness = setup("routine-every", QUIET_ACP);
    let schedule = Json::object(vec![
        ("kind", Json::string("every")),
        ("seconds", Json::from(3600u64)),
        ("starts_at", Json::string("2030-01-01T00:00:00Z")),
    ]);
    create(
        &harness,
        &routine_body("hourly", schedule, vec![]),
        "routine-every-create",
    );
    harness.tick("2030-01-01T05:30:00Z");
    let firing = settle(&harness, "hourly", "2030-01-01T05:31:00Z", "succeeded");
    assert_eq!(
        field(&firing, "scheduled_for"),
        Some("2030-01-01T05:00:00Z")
    );
    assert_eq!(firings(&harness, "hourly").len(), 1);
}

#[test]
fn a_firing_past_the_late_limit_is_skipped_not_run() {
    let harness = setup("routine-late", QUIET_ACP);
    let missed = Json::object(vec![
        ("policy", Json::string("run_latest")),
        ("late_limit_seconds", Json::from(600u32)),
    ]);
    let body = routine_body(
        "late",
        at_schedule("2030-01-01T10:00:00Z"),
        vec![("missed", missed)],
    );
    create(&harness, &body, "routine-late-create");
    harness.tick("2030-01-01T12:00:00Z");
    let firing = firings(&harness, "late")
        .into_iter()
        .next()
        .expect("firing");
    assert_eq!(field(&firing, "run_status"), Some("skipped"));
    assert_eq!(field(&firing, "skip_reason"), Some("outside_late_limit"));
    assert!(harness.open_store().runs().expect("runs").is_empty());
}

#[test]
fn a_disabled_routine_never_fires_and_run_now_still_works() {
    let harness = setup("routine-disabled", QUIET_ACP);
    let body = routine_body(
        "off",
        at_schedule("2030-01-01T10:00:00Z"),
        vec![("enabled", Json::from(false))],
    );
    create(&harness, &body, "routine-disabled-create");
    harness.tick("2030-01-01T10:00:30Z");
    assert!(firings(&harness, "off").is_empty());
    let (status, text) = harness.post("/v1/routines/off/run", Some("routine-off-run-1"), "{}");
    assert_eq!(status, 202, "{text}");
    let firing = settle(&harness, "off", "2030-01-01T10:01:00Z", "succeeded");
    assert_eq!(firing.get("manual").and_then(Json::as_bool), Some(true));
    let (status, text) = harness.post("/v1/routines/off/run", Some("routine-off-run-1"), "{}");
    assert_eq!(status, 200, "a replayed key starts nothing: {text}");
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
}

#[test]
fn two_run_now_calls_at_once_with_one_key_start_one_run() {
    let harness = setup("routine-run-race", QUIET_ACP);
    create(
        &harness,
        &routine_body("tidy", manual_schedule(), vec![]),
        "routine-run-race-create",
    );
    let barrier = std::sync::Barrier::new(3);
    let port = harness.port;
    let results: Vec<(u16, String)> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..2 {
            let barrier = &barrier;
            handles.push(scope.spawn(move || {
                barrier.wait();
                crate::harness::call_port(
                    port,
                    "POST",
                    "/v1/routines/tidy/run",
                    Some("same-run-key"),
                    "{}",
                )
            }));
        }
        barrier.wait();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("join"))
            .collect()
    });
    let accepted = results.iter().filter(|(status, _)| *status == 202).count();
    let replayed = results
        .iter()
        .filter(|(status, text)| *status == 200 && text.contains("\"replayed\":true"))
        .count();
    assert_eq!((accepted, replayed), (1, 1), "{results:?}");
    assert!(support::wait_until(Duration::from_secs(10), || {
        harness.open_store().runs().expect("runs").len() == 1
    }));
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
}

#[test]
fn bad_routines_get_field_errors_the_editor_can_mark() {
    let harness = setup("routine-invalid", QUIET_ACP);
    let cases = [
        (
            cron_schedule("61 * * * *", "UTC"),
            vec![],
            "invalid_cron",
            "schedule.expression",
        ),
        (
            cron_schedule("0 9 * * *", "Mars/Olympus"),
            vec![],
            "unknown_tz",
            "schedule.timezone",
        ),
        (
            manual_schedule(),
            vec![("agent", Json::string("nobody"))],
            "unknown_agent",
            "agent",
        ),
        (
            manual_schedule(),
            vec![("delivery", Json::Null)],
            "field_not_supported",
            "delivery",
        ),
        (
            manual_schedule(),
            vec![("steps", Json::Array(vec![Json::Null, Json::Null]))],
            "steps_not_supported",
            "steps",
        ),
    ];
    for (index, (schedule, extra, code, field_name)) in cases.into_iter().enumerate() {
        let body = routine_body("bad", schedule, extra);
        let key = format!("routine-bad-{index}");
        assert_field_error(&harness, &key, &body, code, field_name);
    }
    let (status, _) = harness.post(
        "/v1/routines",
        None,
        &routine_body("x", manual_schedule(), vec![]),
    );
    assert_eq!(status, 400, "a mutation needs an Idempotency-Key");
}

fn assert_field_error(harness: &Harness, key: &str, body: &str, code: &str, field_name: &str) {
    let (status, text) = harness.post("/v1/routines", Some(key), body);
    assert_eq!(status, 422, "{text}");
    let problem = response_json(&text);
    assert_eq!(field(&problem, "code"), Some(code), "{text}");
    let marked = problem
        .get("details")
        .and_then(|details| details.get("field"));
    assert_eq!(marked.and_then(Json::as_str), Some(field_name), "{text}");
}

#[test]
fn an_assistants_own_schedule_reads_as_a_routine_that_is_changed_on_the_assistant() {
    let harness = setup("routine-assistant", QUIET_ACP);
    harness.write_bot(
        "beta",
        cron_schedule("0 9 * * *", "UTC"),
        vec![],
        "beta's job",
    );
    let (status, text) = harness.get("/v1/routines");
    assert_eq!(status, 200, "{text}");
    let listed = response_json(&text);
    let beta = listed
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| field(item, "id") == Some("assistant:beta"))
        })
        .cloned()
        .expect("assistant schedule listed");
    assert_eq!(field(&beta, "source"), Some("assistant_schedule"));
    assert_eq!(beta.get("editable").and_then(Json::as_bool), Some(false));
    let body = routine_body("beta", manual_schedule(), vec![]);
    let (status, text) = harness.send(
        "PUT",
        "/v1/routines/assistant:beta",
        Some("routine-put-beta"),
        &body,
    );
    assert_eq!(status, 409, "{text}");
    assert_eq!(field(&response_json(&text), "code"), Some("not_editable"));
}

#[test]
fn editing_and_deleting_a_routine_leaves_a_record_of_each_change() {
    let harness = setup("routine-edit", QUIET_ACP);
    create(
        &harness,
        &routine_body("tidy", manual_schedule(), vec![]),
        "routine-edit-create",
    );
    let (status, text) = harness.send(
        "PATCH",
        "/v1/routines/tidy",
        Some("routine-edit-off"),
        r#"{"enabled":false}"#,
    );
    assert_eq!(status, 200, "{text}");
    assert_eq!(
        response_json(&text).get("enabled").and_then(Json::as_bool),
        Some(false)
    );
    let changed = routine_body("tidy", at_schedule("2030-02-01T08:00:00Z"), vec![]);
    let (status, text) = harness.send(
        "PUT",
        "/v1/routines/tidy",
        Some("routine-edit-put"),
        &changed,
    );
    assert_eq!(status, 200, "{text}");
    assert_eq!(
        field(&response_json(&text), "next_fire_at"),
        Some("2030-02-01T08:00:00Z")
    );
    let (status, text) = harness.send("DELETE", "/v1/routines/tidy", Some("routine-edit-del"), "");
    assert_eq!(status, 200, "{text}");
    let (status, _) = harness.get("/v1/routines/tidy");
    assert_eq!(status, 404);
    let changes: Vec<String> = harness
        .open_store()
        .records()
        .expect("records")
        .iter()
        .filter(|record| field(record, "reason") == Some("routine changed"))
        .filter_map(|record| {
            record
                .get("raw")
                .and_then(|raw| field(raw, "change"))
                .map(str::to_string)
        })
        .collect();
    assert_eq!(changes, ["created", "disabled", "updated", "deleted"]);
}
