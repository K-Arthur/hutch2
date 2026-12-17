use hutch_daemon::supervisor::paths;

use crate::harness::*;

#[test]
fn layer_one_avoids_context_limit_and_keeps_head_approvals_tail() {
    let fixture = fixture("ctx-layer-one", 100_000, Some(30_000), "unused");
    fixture.attribution.set("run-l1", "default");
    seed_run(&fixture.store, "run-l1");
    let body = body_with(long_history(8, 5_000));
    assert_eq!(
        post_raw(&fixture.server, &body),
        400,
        "raw history must fail"
    );
    let (status, response) = post_proxy(&fixture, &body);
    assert_eq!(status, 200, "{response}");
    let outbound = upstream_requests(&fixture.server, false)
        .last()
        .cloned()
        .expect("main upstream request");
    let text = outbound.to_string();
    assert!(
        messages_len(&outbound) < 30_000,
        "processed body is still too large"
    );
    assert!(text.contains("[observation collapsed:"));
    assert!(text.contains("outcome=ok"));
    assert!(text.contains("[truncated: kept=4096 of"));
    assert!(text.contains("You are Hutch. Standing rules: never delete."));
    assert!(text.contains("TASK: finish the context management slice."));
    assert!(text.contains("approval.decided"));
    assert!(text.contains("approval-1"));
    assert!(text.contains("STEP-7 plan for context"));
    assert!(text.contains("OUTPUT-7-START"));
    assert!(!text.contains("OUTPUT-0-START"));
    assert!(!text.contains("OUTPUT-7-END"));
    assert_stored_transcript_untouched(&fixture);
    assert_transcript_matches_unprocessed_baseline();
}

fn assert_stored_transcript_untouched(fixture: &Fixture) {
    let raw = std::fs::read_to_string(paths::transcript_path(&fixture.app_data)).expect("store");
    assert!(!raw.contains("[observation collapsed:"));
    assert!(!raw.contains("[truncated: kept="));
    assert!(!raw.contains("hutch:context"));
}

fn assert_transcript_matches_unprocessed_baseline() {
    let processed = fixture("ctx-layer-one-processed", 100_000, Some(30_000), "unused");
    processed.attribution.set("run-l1", "default");
    seed_run(&processed.store, "run-l1");
    let body = body_with(long_history(8, 5_000));
    let (status, response) = post_proxy(&processed, &body);
    assert_eq!(status, 200, "{response}");

    let baseline = fixture("ctx-layer-one-baseline", 100_000, Some(30_000), "unused");
    baseline.attribution.set("run-l1", "default");
    seed_run(&baseline.store, "run-l1");
    let (status, response) = post_proxy(&baseline, &body_with(long_history(8, 10)));
    assert_eq!(status, 200, "{response}");

    assert_eq!(
        normalize_records(&processed.store),
        normalize_records(&baseline.store)
    );
}
