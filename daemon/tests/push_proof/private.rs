use std::time::Duration;

use hutch_daemon::json::Json;

use crate::harness::{APPROVAL_SCRIPT, Harness};

fn assert_no_push(harness: &Harness) {
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        harness.transport.token_count(),
        0,
        "a private run requested an FCM token"
    );
    assert_eq!(
        harness.transport.fcm_count(),
        0,
        "a private run sent a push"
    );
}

fn create_private_pending(harness: &Harness) -> (String, String) {
    let (status, run) =
        harness.create_private("PRIVATE-PROMPT-SECRET please", "private-push-key-0001");
    assert_eq!(status, 201, "{run}");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    assert!(run_id.starts_with("private-"), "{run_id}");
    let approval = harness.wait_for_pending(Some(&run_id));
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    (run_id, approval_id)
}

fn assert_store_empty(harness: &Harness) {
    let records = harness.store().records().expect("records");
    let unexpected: Vec<&Json> = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) != Some("pairing"))
        .collect();
    assert!(
        unexpected.is_empty(),
        "a private run wrote a transcript record: {unexpected:?}"
    );
    let pairing = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("pairing"))
        .count();
    assert_eq!(
        pairing, 2,
        "only the setup pairing events belong in the store"
    );
    let serialized = Json::Array(records).to_string();
    for marker in [
        "PRIVATE-PROMPT-SECRET",
        "context.condense",
        "fake-device-token-0001",
    ] {
        assert!(
            !serialized.contains(marker),
            "private store leaked {marker}"
        );
    }
}

fn assert_private_finished_clean(harness: &Harness, run_id: &str) {
    assert_no_push(harness);
    assert_store_empty(harness);
    let approvals = harness.get_ok("/v1/approvals");
    assert!(
        approvals
            .as_array()
            .expect("approvals")
            .iter()
            .all(|item| item.get("run_id").and_then(Json::as_str) != Some(run_id))
    );
    let registry =
        std::fs::read_to_string(harness.app_data().join("push/devices.json")).expect("registry");
    assert!(registry.contains("fake-device-token-0001"));
}

#[test]
fn a_private_run_never_produces_a_push_at_any_point() {
    let harness = Harness::new_with_providers("push-private", APPROVAL_SCRIPT);
    harness.register("fake-device-token-0001");
    harness.pair_phone("fake-device-token-0001");
    let (run_id, approval_id) = create_private_pending(&harness);
    assert_no_push(&harness);
    assert_store_empty(&harness);
    let (status, decided) = harness.decide(
        &approval_id,
        "private-push-decision-0001",
        "approve_once",
        true,
    );
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        decided.get("state").and_then(Json::as_str),
        Some("approved")
    );
    harness.wait_for_run_state(&run_id, "completed");
    assert_private_finished_clean(&harness, &run_id);
}
