use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::MAX_CONDENSE_REQUEST_TOKENS;

use crate::harness::*;
use crate::history::message;
use crate::provider_support::{MockResponse, MockServer, chat_body, write_policy};

const SUMMARY: &str = "Goal: ship context management\nProgress: layer one implemented\nRemaining work: add layer two\nOpen approvals: approval-1 pending\nCritical files: daemon/src/provider/context/mod.rs\nFailing tests: context_management::long_run";
const BILLING_MARKER: &str = "PROVIDER-BILLING-RAW-MARKER";

fn chunked_history(exchanges: usize, bytes: usize) -> Vec<Json> {
    let mut messages = vec![
        message("system", "You are Hutch. Standing rules: never delete."),
        message("user", "TASK: finish the context hardening slice."),
    ];
    for index in 0..exchanges {
        messages.push(message(
            "assistant",
            &format!("STEP-{index}-{}", "a".repeat(bytes)),
        ));
        messages.push(message(
            "user",
            &format!("NEXT-{index}-{}", "b".repeat(bytes)),
        ));
    }
    messages
}

fn oversized_history(bytes: usize) -> Vec<Json> {
    let mut messages = vec![
        message("system", "You are Hutch. Standing rules: never delete."),
        message("user", "TASK: finish the context hardening slice."),
        message("assistant", &format!("HUGE-{}", "z".repeat(bytes))),
        message("user", "continue"),
    ];
    for index in 1..5 {
        messages.push(message(
            "assistant",
            &format!("STEP-{index} plan for context"),
        ));
        messages.push(message("user", &format!("NEXT-{index}")));
    }
    messages
}

pub(super) fn context_records(store: &hutch_daemon::store::Store) -> Vec<Json> {
    store
        .records()
        .expect("records")
        .into_iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("context.condense"))
        .collect()
}

fn blocked_events(store: &hutch_daemon::store::Store) -> Vec<Json> {
    context_records(store)
        .into_iter()
        .filter(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("event"))
                .and_then(Json::as_str)
                == Some("context.condense.blocked")
        })
        .collect()
}

#[test]
fn oversized_span_condenses_in_chunks_under_the_hard_request_cap() {
    let fixture = fixture("ctx-hardening-chunks", 200, None, SUMMARY);
    fixture.attribution.set("run-chunks", "default");
    seed_run(&fixture.store, "run-chunks");
    let (status, response) = post_proxy(&fixture, &body_with(chunked_history(10, 3000)));
    assert_eq!(status, 200, "{response}");
    let condenser = upstream_requests(&fixture.server, true);
    assert!(condenser.len() >= 2, "expected chunked condense calls");
    for body in &condenser {
        let tokens = (body.to_string().len() as u64).div_ceil(4);
        assert!(
            tokens <= MAX_CONDENSE_REQUEST_TOKENS,
            "condense request estimate {tokens} exceeded cap"
        );
        assert_eq!(
            body.get("model").and_then(Json::as_str),
            Some("cheap-model")
        );
    }
    let main = upstream_requests(&fixture.server, false);
    let text = main[0].to_string();
    assert!(text.contains("[context summary]"), "{text}");
    assert!(
        text.matches("Goal: ship context management").count() >= condenser.len(),
        "each chunk summary must join the running summary"
    );
    let events = context_records(&fixture.store);
    let raw = events
        .iter()
        .find(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("event"))
                .and_then(Json::as_str)
                == Some("context.condense")
        })
        .and_then(|record| record.get("payload"))
        .expect("condense event");
    assert_eq!(
        raw.get("chunks").and_then(Json::as_u64),
        Some(condenser.len() as u64)
    );
}

#[test]
fn budget_refusal_degrades_plainly_and_stops_condensing() {
    let fixture = fixture("ctx-hardening-budget", 200, None, SUMMARY);
    write_policy(
        &fixture.app_data,
        &fixture.app_data.join("workspace"),
        r#"{"per_run_usd": 0.0}"#,
    );
    fixture.attribution.set("run-budget", "default");
    seed_run(&fixture.store, "run-budget");
    let body = body_with(long_history(8, 5_000));
    let (status, response) = post_proxy(&fixture, &body);
    assert_eq!(status, 200, "{response}");
    assert!(upstream_requests(&fixture.server, true).is_empty());
    assert_eq!(upstream_requests(&fixture.server, false).len(), 1);
    let blocked = blocked_events(&fixture.store);
    assert_eq!(blocked.len(), 1);
    assert_blocked_shape(&blocked[0], "run_budget");
    let detail = fixture
        .store
        .run("run-budget")
        .expect("detail")
        .expect("run");
    assert_eq!(
        detail.to_json().get("context_accounting"),
        Some(&Json::Null),
        "a blocked-only run must not invent accounting numbers"
    );
    let again = post_proxy(&fixture, &body);
    assert_eq!(again.0, 200, "{}", again.1);
    assert!(upstream_requests(&fixture.server, true).is_empty());
    assert_eq!(blocked_events(&fixture.store).len(), 1);
}

#[test]
fn hard_cap_refusal_degrades_plainly() {
    let fixture = fixture("ctx-hardening-cap", 200, None, SUMMARY);
    fixture.attribution.set("run-cap", "default");
    seed_run(&fixture.store, "run-cap");
    let (status, response) = post_proxy(&fixture, &body_with(oversized_history(24_000)));
    assert_eq!(status, 200, "{response}");
    assert!(upstream_requests(&fixture.server, true).is_empty());
    let blocked = blocked_events(&fixture.store);
    assert_eq!(blocked.len(), 1);
    assert_blocked_shape(&blocked[0], "condense_cap");
}

fn assert_blocked_shape(record: &Json, kind: &str) {
    assert_eq!(
        record.get("schema_version").and_then(Json::as_str),
        Some(hutch_daemon::store::SCHEMA_VERSION)
    );
    assert_eq!(
        record.get("type").and_then(Json::as_str),
        Some("context.condense")
    );
    let raw = record.get("payload").expect("payload");
    assert_eq!(
        raw.get("event").and_then(Json::as_str),
        Some("context.condense.blocked")
    );
    assert_eq!(raw.get("blocked").and_then(Json::as_bool), Some(true));
    assert_eq!(raw.get("resumable").and_then(Json::as_bool), Some(true));
    assert_eq!(raw.get("kind").and_then(Json::as_str), Some(kind));
    let plain = raw
        .get("plain_language")
        .and_then(Json::as_str)
        .expect("plain_language");
    assert!(plain.contains("blocked"), "{plain}");
    assert!(plain.contains("stays resumable from the store"), "{plain}");
    let route = raw.get("housekeeping_route").expect("housekeeping_route");
    assert_eq!(route.get("provider").and_then(Json::as_str), Some("test"));
    assert_eq!(
        route.get("model").and_then(Json::as_str),
        Some("cheap-model")
    );
}

fn billing_fixture(name: &str) -> Fixture {
    let server = MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("cheap-model");
        if is_condenser_request(&body) {
            return MockResponse::status(
                402,
                Json::object(vec![(
                    "error",
                    Json::object(vec![(
                        "message",
                        Json::string(format!("{BILLING_MARKER}: insufficient credit balance")),
                    )]),
                )]),
            );
        }
        MockResponse::json(chat_body("gen-main", model, None, "DONE", 30, 5, 0, None))
    }));
    fixture_with_server(name, 200, server)
}

fn assert_billing_record(record: &Json) {
    let raw = record.get("payload").expect("payload");
    assert_eq!(
        raw.get("kind").and_then(Json::as_str),
        Some("provider_billing")
    );
    assert_eq!(
        raw.get("first_check").and_then(Json::as_str),
        Some("housekeeping_route")
    );
    let diagnostic = raw.get("diagnostic").expect("diagnostic");
    assert_eq!(
        diagnostic.get("first_check").and_then(Json::as_str),
        Some("housekeeping_route")
    );
    let checks = diagnostic
        .get("checks")
        .and_then(Json::as_array)
        .expect("checks");
    assert_eq!(checks[0].as_str(), Some("housekeeping_route"));
    let plain = raw
        .get("plain_language")
        .and_then(Json::as_str)
        .expect("plain");
    assert!(
        plain.contains("Housekeeping route checked first"),
        "{plain}"
    );
    assert!(
        plain.contains("provider test and model cheap-model"),
        "{plain}"
    );
    let what = raw.get("why").and_then(Json::as_str).expect("why");
    assert!(what.contains("billing"), "{what}");
}

#[test]
fn billing_failure_checks_housekeeping_route_first_and_leaks_no_provider_text() {
    let fixture = billing_fixture("ctx-hardening-billing");
    fixture.attribution.set("run-billing", "default");
    seed_run(&fixture.store, "run-billing");
    let body = body_with(long_history(8, 5_000));
    let (status, response) = post_proxy(&fixture, &body);
    assert_eq!(status, 200, "{response}");
    assert!(response.contains("DONE"));
    assert!(!response.contains(BILLING_MARKER));
    assert_eq!(upstream_requests(&fixture.server, false).len(), 1);
    assert_eq!(upstream_requests(&fixture.server, true).len(), 1);
    let blocked = blocked_events(&fixture.store);
    assert_eq!(blocked.len(), 1);
    assert_billing_record(&blocked[0]);
    let serialized = Json::Array(fixture.store.records().expect("records")).to_string();
    assert!(!serialized.contains(BILLING_MARKER));
    let run_detail = Json::object(vec![(
        "detail",
        fixture
            .store
            .run("run-billing")
            .expect("run")
            .expect("some")
            .to_json(),
    )]);
    assert!(!run_detail.to_string().contains(BILLING_MARKER));
    let again = post_proxy(&fixture, &body);
    assert_eq!(again.0, 200, "{}", again.1);
    assert_eq!(upstream_requests(&fixture.server, true).len(), 1);
    assert_eq!(blocked_events(&fixture.store).len(), 1);
}
