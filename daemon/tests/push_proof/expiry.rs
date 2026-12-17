use std::time::{Duration, Instant};

use hutch_daemon::json::Json;

use crate::harness::{APPROVAL_SCRIPT, Harness};

fn create_expiring_approval(harness: &Harness) -> String {
    let (status, approval) = harness.post(
        "/v1/push/test",
        Some("expiry-trigger-key-0001"),
        r#"{"summary":"Expiry proof"}"#,
    );
    assert_eq!(status, 201, "{approval}");
    harness.wait_for_fcm_sends(1);
    approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string()
}

fn wait_for_expired(harness: &Harness, approval_id: &str) {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let current = harness.get_ok(&format!("/v1/approvals/{approval_id}"));
        if current.get("state").and_then(Json::as_str) == Some("expired") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "proof approval never expired: {current}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn assert_expired_refusal(harness: &Harness, approval_id: &str) {
    let (status, refused) = harness.decide(
        approval_id,
        "expiry-decision-key-0001",
        "approve_once",
        true,
    );
    assert_eq!(status, 409, "an expired decision was accepted: {refused}");
    assert_eq!(
        refused.get("code").and_then(Json::as_str),
        Some("approval_decision_failed")
    );
    assert!(
        refused
            .get("message")
            .and_then(Json::as_str)
            .is_some_and(|message| message.contains("expired")),
        "{refused}"
    );
    let records = harness.store().records().expect("records");
    let decided = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("approval.decided"))
        .count();
    assert_eq!(decided, 0, "an expired approval recorded a decision");
    let expired = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("approval.expired"))
        .count();
    assert_eq!(expired, 1);
    let current = harness.get_ok(&format!("/v1/approvals/{approval_id}"));
    assert_eq!(current.get("state").and_then(Json::as_str), Some("expired"));
    assert_eq!(harness.transport.fcm_count(), 1);
}

#[test]
fn a_phone_decision_after_expiry_is_refused_and_changes_nothing() {
    let harness = Harness::new_with_ttl("push-expiry", APPROVAL_SCRIPT, 30);
    harness.register("fake-device-token-0001");
    harness.pair_phone("fake-device-token-0001");
    let approval_id = create_expiring_approval(&harness);
    wait_for_expired(&harness, &approval_id);
    assert_expired_refusal(&harness, &approval_id);
}
