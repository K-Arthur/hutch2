use hutch_daemon::json::Json;

use crate::harness::*;

const SUMMARY: &str = "Goal: ship context management\nProgress: layer one implemented\nRemaining work: add layer two\nOpen approvals: approval-1 pending\nCritical files: daemon/src/provider/context/mod.rs\nFailing tests: context_management::long_run";

#[test]
fn layer_two_condenses_once_per_span_and_records_cost_and_event() {
    let fixture = fixture("ctx-layer-two", 200, None, SUMMARY);
    fixture.attribution.set("run-l2", "default");
    seed_run(&fixture.store, "run-l2");
    let body = body_with(long_history(8, 5_000));
    for _ in 0..2 {
        let (status, response) = post_proxy(&fixture, &body);
        assert_eq!(status, 200, "{response}");
    }
    assert_summary_outbound(&fixture);
    assert_one_condense_event(&fixture);
}

fn assert_summary_outbound(fixture: &Fixture) {
    let main = upstream_requests(&fixture.server, false);
    assert_eq!(main.len(), 2);
    for request in &main {
        let text = request.to_string();
        assert!(text.contains("[context summary]"), "{text}");
        assert!(text.contains("Goal: ship context management"));
        assert!(text.contains("Progress: layer one implemented"));
        assert!(text.contains("Remaining work: add layer two"));
        assert!(text.contains("Open approvals: approval-1 pending"));
        assert!(text.contains("Critical files: daemon/src/provider/context/mod.rs"));
        assert!(text.contains("Failing tests: context_management::long_run"));
        assert!(text.contains("[truncated: kept=4096 of"));
        assert!(text.contains("approval.decided"));
    }
    let condenser = upstream_requests(&fixture.server, true);
    assert_eq!(
        condenser.len(),
        1,
        "condenser must not fire twice on the same span"
    );
    assert_eq!(
        condenser[0].get("model").and_then(Json::as_str),
        Some("cheap-model"),
        "a non-private condenser must route to the cheap tier"
    );
    assert!(condenser[0].to_string().contains("[observation collapsed:"));
}

fn assert_one_condense_event(fixture: &Fixture) {
    let records = fixture.store.records().expect("records");
    let events = condense_records(&records);
    assert_eq!(events.len(), 1, "exactly one condense event per span");
    assert_condense_shape(events[0].get("raw").expect("raw"));
    assert_budget_ticks(&records);
    let detail = fixture.store.run("run-l2").expect("detail").expect("run");
    assert!(detail.unmapped.iter().any(|record| {
        record
            .get("raw")
            .and_then(|raw| raw.get("event"))
            .and_then(Json::as_str)
            == Some("context.condense")
    }));
}

fn condense_records(records: &[Json]) -> Vec<&Json> {
    records
        .iter()
        .filter(|record| record.get("source").and_then(Json::as_str) == Some("hutch:context"))
        .collect()
}

fn assert_condense_shape(raw: &Json) {
    assert_eq!(
        raw.get("event").and_then(Json::as_str),
        Some("context.condense")
    );
    let threshold = raw.get("threshold").expect("threshold");
    assert_eq!(threshold.get("fraction").and_then(Json::as_f64), Some(0.7));
    assert_eq!(
        threshold.get("context_length").and_then(Json::as_u64),
        Some(200)
    );
    assert_eq!(
        threshold.get("threshold_tokens").and_then(Json::as_u64),
        Some(140)
    );
    let before = raw
        .get("before_tokens")
        .and_then(Json::as_u64)
        .expect("before_tokens");
    let after = raw
        .get("after_tokens")
        .and_then(Json::as_u64)
        .expect("after_tokens");
    assert!(before >= 140, "{before}");
    assert!(after < before, "{before} -> {after}");
    let model = raw.get("model_used").expect("model_used");
    assert_eq!(model.get("provider").and_then(Json::as_str), Some("test"));
    assert_eq!(
        model.get("model").and_then(Json::as_str),
        Some("cheap-model")
    );
}

fn assert_budget_ticks(records: &[Json]) {
    let ticks: Vec<&Json> = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .collect();
    assert_eq!(ticks.len(), 3);
    let condense_ticks: Vec<&Json> = ticks
        .iter()
        .copied()
        .filter(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("cost"))
                .and_then(|cost| cost.get("cost_id"))
                .and_then(Json::as_str)
                .is_some_and(|id| id.contains("condense"))
        })
        .collect();
    assert_eq!(condense_ticks.len(), 1);
}
