use hutch_daemon::json::Json;
use hutch_daemon::provider::routing::PinnedRoute;
use hutch_daemon::supervisor::paths;

use crate::harness::*;

const PRIVATE_SUMMARY: &str = "PRIVATE-SUMMARY-MARKER\nGoal: private goal\nProgress: private progress\nRemaining work: private remaining\nOpen approvals: approval-1 pending\nCritical files: src/private.rs\nFailing tests: none";

#[test]
fn private_run_exercises_both_layers_and_stores_only_cost_ticks() {
    let fixture = fixture("ctx-private", 200, None, PRIVATE_SUMMARY);
    let run_id = "private-ctx-1";
    fixture.attribution.set_private(
        run_id,
        "default",
        PinnedRoute {
            provider_id: "test".to_string(),
            model_id: "cloud-model".to_string(),
        },
    );
    let body = body_with(long_history(8, 5_000));
    let (status, response) = post_proxy(&fixture, &body);
    assert_eq!(status, 200, "{response}");
    assert_private_outbound(&fixture);
    assert_cost_only(&fixture);
}

fn assert_private_outbound(fixture: &Fixture) {
    let main = upstream_requests(&fixture.server, false);
    assert_eq!(main.len(), 1);
    let text = main[0].to_string();
    assert!(text.contains("[truncated: kept=4096 of"));
    assert!(text.contains("[context summary]"));
    assert!(text.contains("PRIVATE-SUMMARY-MARKER"));
    assert!(text.contains("Goal: private goal"));
    let condenser = upstream_requests(&fixture.server, true);
    assert_eq!(condenser.len(), 1);
    assert_eq!(
        condenser[0].get("model").and_then(Json::as_str),
        Some("cloud-model"),
        "a private condenser must keep the run's own model"
    );
    assert!(condenser[0].to_string().contains("[observation collapsed:"));
}

fn assert_cost_only(fixture: &Fixture) {
    let records = fixture.store.records().expect("records");
    assert_eq!(records.len(), 2, "{records:?}");
    assert!(
        records
            .iter()
            .all(|record| record.get("type").and_then(Json::as_str) == Some("budget.tick"))
    );
    let condense_ticks = records
        .iter()
        .filter(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("cost"))
                .and_then(|cost| cost.get("cost_id"))
                .and_then(Json::as_str)
                .is_some_and(|id| id.contains("condense"))
        })
        .count();
    assert_eq!(condense_ticks, 1);
    for record in &records {
        let payload = record.get("payload").expect("payload");
        assert!(payload.get("prompt").is_none());
        assert!(payload.get("content").is_none());
    }
    let raw = std::fs::read_to_string(paths::transcript_path(&fixture.app_data)).expect("store");
    for marker in [
        "PRIVATE-SUMMARY-MARKER",
        "context.condense",
        "hutch:context",
        "[context summary]",
        "approval.decided",
        "TASK: finish",
    ] {
        assert!(!raw.contains(marker), "private store leaked {marker}");
    }
}
