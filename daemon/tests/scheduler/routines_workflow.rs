//! A three-step routine failing at step 2, its alert and history, and the
//! rule that a run which may have acted is never retried on its own.

use hutch_daemon::json::Json;
use std::collections::BTreeSet;
use std::net::TcpListener;

use crate::harness::{Harness, manual_schedule, response_json};
use crate::routines::{QUIET_ACP, create, field, firings, routine_body, settle};

fn setup(name: &str) -> Harness {
    let harness = Harness::new(name, QUIET_ACP, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha's job");
    harness
}

fn run_now(harness: &Harness, id: &str, key: &str) {
    let (status, body) = harness.post(&format!("/v1/routines/{id}/run"), Some(key), "{}");
    assert_eq!(status, 202, "{body}");
}

fn closed_page_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    format!("http://127.0.0.1:{port}/gone")
}

fn three_step_body(url: &str) -> Json {
    Json::Array(vec![
        Json::object(vec![
            ("kind", Json::string("agent_turn")),
            ("instruction", Json::string("Step one asks")),
        ]),
        Json::object(vec![
            ("kind", Json::string("condition")),
            ("check", Json::string("page_changed")),
            ("url", Json::string(url)),
        ]),
        Json::object(vec![
            ("kind", Json::string("notify")),
            ("text", Json::string("Step three reports")),
        ]),
    ])
}

fn alert_count(harness: &Harness) -> usize {
    harness
        .open_store()
        .records()
        .expect("records")
        .iter()
        .filter(|record| field(record, "reason") == Some("routine failure alert"))
        .count()
}

fn three_step_routine(harness: &Harness, url: &str) {
    let retry = Json::object(vec![
        ("max_attempts", Json::from(1u32)),
        ("backoff_seconds", Json::Array(vec![Json::from(30u32)])),
    ]);
    let alert = Json::object(vec![
        ("after_failures", Json::from(1u32)),
        ("cooldown_seconds", Json::from(3_600u32)),
    ]);
    let body = routine_body(
        "order-check",
        manual_schedule(),
        vec![
            ("steps", three_step_body(url)),
            ("retry", retry),
            ("failure_alert", alert),
        ],
    );
    create(harness, &body, "routine-three-step-create");
}

fn assert_three_step_history(harness: &Harness) {
    let history = firings(harness, "order-check");
    assert_eq!(history.len(), 1);
    let steps = history[0]
        .get("steps")
        .and_then(Json::as_array)
        .expect("history steps");
    let labels: Vec<&str> = steps
        .iter()
        .filter_map(|step| field(step, "label"))
        .collect();
    assert_eq!(
        labels,
        ["Ask", "Only if the page text changed", "Notify"],
        "{history:?}"
    );
    let statuses: Vec<&str> = steps
        .iter()
        .filter_map(|step| field(step, "status"))
        .collect();
    assert_eq!(statuses, ["done", "failed", "queued"]);
}

#[test]
fn a_three_step_routine_fails_at_step_2_alerts_once_and_history_shows_each_step() {
    let harness = setup("routine-three-step-fail");
    let url = closed_page_url();
    three_step_routine(&harness, &url);
    run_now(&harness, "order-check", "routine-three-step-run-1");
    let firing = settle(&harness, "order-check", "2030-01-01T10:00:00Z", "failed");
    let steps = firing.get("steps").and_then(Json::as_array).expect("steps");
    let statuses: Vec<&str> = steps
        .iter()
        .map(|step| field(step, "kind").unwrap_or(""))
        .collect();
    assert_eq!(statuses, ["agent_turn", "condition", "notify"], "{firing}");
    assert_eq!(field(&steps[0], "status"), Some("done"));
    assert_eq!(field(&steps[1], "status"), Some("failed"));
    assert_eq!(field(&steps[1], "code"), Some("page_unavailable"));
    assert_eq!(field(&steps[2], "status"), Some("queued"));
    assert_eq!(alert_count(&harness), 1, "one failure triggers one alert");
    assert_three_step_history(&harness);
    run_now(&harness, "order-check", "routine-three-step-run-2");
    settle(&harness, "order-check", "2030-01-01T10:05:00Z", "failed");
    assert_eq!(
        alert_count(&harness),
        1,
        "the cooldown kept the repeat alert back"
    );
}

#[test]
fn a_run_that_may_have_acted_is_never_retried_after_a_later_step_fails() {
    let harness = setup("routine-prior-effect");
    let retry = Json::object(vec![
        ("max_attempts", Json::from(3u32)),
        ("backoff_seconds", Json::Array(vec![Json::from(30u32)])),
    ]);
    let steps = Json::Array(vec![
        Json::object(vec![
            ("kind", Json::string("notify")),
            ("text", Json::string("first notice")),
        ]),
        Json::object(vec![
            ("kind", Json::string("condition")),
            ("check", Json::string("page_changed")),
            ("url", Json::string(closed_page_url())),
        ]),
    ]);
    let body = routine_body(
        "acted-run",
        manual_schedule(),
        vec![("steps", steps), ("retry", retry)],
    );
    create(&harness, &body, "routine-prior-effect-create");
    run_now(&harness, "acted-run", "routine-prior-effect-run-1");
    let firing = settle(&harness, "acted-run", "2030-01-01T10:00:00Z", "unknown");
    let numbers: BTreeSet<u64> = firing
        .get("attempts")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|attempt| attempt.get("attempt").and_then(Json::as_u64))
        .collect();
    assert_eq!(numbers, BTreeSet::from([1]), "{firing}");
    assert_eq!(field(&firing, "completion_status"), Some("unknown"));
    let retries = harness
        .open_store()
        .records()
        .expect("records")
        .iter()
        .filter(|record| field(record, "reason") == Some("routine retry scheduled"))
        .count();
    assert_eq!(retries, 0, "a run that already delivered was not retried");
    harness.tick("2030-01-01T10:05:00Z");
    assert_eq!(
        firings(&harness, "acted-run").len(),
        1,
        "no retry firing appeared"
    );
    let (status, body) = harness.get("/v1/routines/deliveries?target=feed&kind=notify");
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        response_json(&body).as_array().map(<[_]>::len),
        Some(1),
        "the notice was delivered once, not repeated"
    );
}
