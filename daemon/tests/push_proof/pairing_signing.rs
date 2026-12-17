use std::time::Duration;

use ed25519_dalek::SigningKey;

use super::*;
use crate::harness::APPROVAL_SCRIPT;
use crate::harness_support::{now_millis, signed_headers};

#[test]
fn signed_approve_and_deny_apply_and_record_phone_origin() {
    let harness = Harness::new("pair-signed", APPROVAL_SCRIPT);
    harness.register(TOKEN);
    harness.pair_phone(TOKEN);
    let run_id = harness.create_run("delete the disposable file", "pair-run-key-0001");
    let approval = harness.wait_for_pending(Some(&run_id));
    let approve_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let (status, decided) =
        harness.decide(&approve_id, "pair-approve-key-0001", "approve_once", true);
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        decided.get("state").and_then(Json::as_str),
        Some("approved")
    );
    assert_eq!(
        decided.get("decided_by").and_then(Json::as_str),
        Some("phone")
    );
    harness.wait_for_run_state(&run_id, "completed");
    let deny_id = pending_proof(&harness, "pair-proof-key-0001");
    let pending = harness.get_ok(&format!("/v1/approvals/{deny_id}"));
    assert_eq!(
        pending.get("decided_by"),
        Some(&Json::Null),
        "a pending approval should expose a null decided_by"
    );
    let (status, denied) = harness.decide(&deny_id, "pair-deny-key-0001", "deny", true);
    assert_eq!(status, 200, "{denied}");
    assert_eq!(denied.get("state").and_then(Json::as_str), Some("denied"));
    assert_eq!(
        denied.get("decided_by").and_then(Json::as_str),
        Some("phone")
    );
    let records = harness.store().records().expect("records");
    let decisions: Vec<_> = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("approval.decided"))
        .collect();
    assert_eq!(decisions.len(), 2);
    for record in decisions {
        assert_eq!(
            record
                .get("payload")
                .and_then(|payload| payload.get("decided_by"))
                .and_then(Json::as_str),
            Some("phone")
        );
    }
}

#[test]
fn unsigned_decision_claiming_phone_origin_is_refused() {
    let harness = Harness::new("pair-unsigned", APPROVAL_SCRIPT);
    harness.register(TOKEN);
    harness.pair_phone(TOKEN);
    let approval_id = pending_proof(&harness, "pair-unsigned-proof-0001");
    let (status, refused) = harness.post_with_headers(
        &format!("/v1/approvals/{approval_id}/decision"),
        Some("pair-unsigned-key-0001"),
        &[("X-Hutch-Client", "android")],
        r#"{"decision":"approve_once"}"#,
    );
    assert_eq!(status, 403, "{refused}");
    assert_eq!(code(&refused), "phone_signature_required");
    let current = harness.get_ok(&format!("/v1/approvals/{approval_id}"));
    assert_eq!(current.get("state").and_then(Json::as_str), Some("pending"));
    let records = harness.store().records().expect("records");
    assert!(
        records
            .iter()
            .all(|record| record.get("type").and_then(Json::as_str) != Some("approval.decided"))
    );
}

#[test]
fn replayed_signed_decision_is_refused() {
    let harness = Harness::new("pair-replay", APPROVAL_SCRIPT);
    harness.register(TOKEN);
    let phone = harness.pair_phone(TOKEN);
    let approval_id = pending_proof(&harness, "pair-replay-proof-0001");
    let timestamp = now_millis();
    let nonce = "0123456789abcdef0123456789abcdef";
    let headers = signed_headers(
        &phone.device_id,
        &phone.signing,
        &approval_id,
        "approve_once",
        &timestamp,
        nonce,
    );
    let (status, first) = signed_post(
        &harness,
        &approval_id,
        "pair-replay-key-0001",
        "approve_once",
        &headers,
    );
    assert_eq!(status, 200, "{first}");
    let (status, replay) = signed_post(
        &harness,
        &approval_id,
        "pair-replay-key-0002",
        "approve_once",
        &headers,
    );
    assert_eq!(status, 409, "{replay}");
    assert_eq!(code(&replay), "decision_replayed");
    let records = harness.store().records().expect("records");
    let decisions = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("approval.decided"))
        .count();
    assert_eq!(decisions, 1, "the replay wrote a second decision");
}

fn assert_signed_refusal(
    harness: &Harness,
    approval_id: &str,
    key: &str,
    decision: &str,
    headers: &[(String, String)],
    expected: &str,
) {
    let (status, refused) = signed_post(harness, approval_id, key, decision, headers);
    assert_eq!(status, 403, "{refused}");
    assert_eq!(code(&refused), expected);
}

#[test]
fn forged_decision_signed_by_unpaired_key_is_refused() {
    let harness = Harness::new("pair-forged", APPROVAL_SCRIPT);
    harness.register(TOKEN);
    let phone = harness.pair_phone(TOKEN);
    let approval_id = pending_proof(&harness, "pair-forged-proof-0001");
    let stranger = SigningKey::from_bytes(&[42u8; 32]);
    let stranger_id = format!("dev-{}", "0".repeat(16));
    let timestamp = now_millis();
    let nonce = "feedfacefeedfacefeedfacefeedface";
    let forged = signed_headers(
        &stranger_id,
        &stranger,
        &approval_id,
        "approve_once",
        &timestamp,
        nonce,
    );
    assert_signed_refusal(
        &harness,
        &approval_id,
        "pair-forged-key-0001",
        "approve_once",
        &forged,
        "phone_device_not_paired",
    );
    let wrong_key = signed_headers(
        &phone.device_id,
        &stranger,
        &approval_id,
        "approve_once",
        &timestamp,
        nonce,
    );
    assert_signed_refusal(
        &harness,
        &approval_id,
        "pair-forged-key-0002",
        "approve_once",
        &wrong_key,
        "phone_signature_invalid",
    );
    let stale = signed_headers(
        &phone.device_id,
        &phone.signing,
        &approval_id,
        "approve_once",
        "1000000",
        nonce,
    );
    assert_signed_refusal(
        &harness,
        &approval_id,
        "pair-forged-key-0003",
        "approve_once",
        &stale,
        "phone_signature_invalid",
    );
    let current = harness.get_ok(&format!("/v1/approvals/{approval_id}"));
    assert_eq!(current.get("state").and_then(Json::as_str), Some("pending"));
}

#[test]
fn removed_phone_can_no_longer_decide_or_receive_pushes() {
    let harness = Harness::new("pair-remove", APPROVAL_SCRIPT);
    harness.register(TOKEN);
    let phone = harness.pair_phone(TOKEN);
    let approval_id = pending_proof(&harness, "pair-remove-proof-0001");
    harness.wait_for_fcm_sends(1);
    let before = harness.transport.fcm_count();
    let (status, removed) = harness.delete_ok(&format!("/v1/pairing/devices/{}", phone.device_id));
    assert_eq!(status, 200, "{removed}");
    assert_eq!(removed.get("removed").and_then(Json::as_bool), Some(true));
    assert_eq!(
        harness
            .get_ok("/v1/pairing/devices")
            .as_array()
            .expect("paired")
            .len(),
        0
    );
    let (status, refused) = harness.decide(&approval_id, "pair-remove-key-0001", "deny", true);
    assert_eq!(status, 403, "{refused}");
    assert_eq!(code(&refused), "phone_device_not_paired");
    let next_id = pending_proof(&harness, "pair-remove-proof-0002");
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        harness.transport.fcm_count(),
        before,
        "a removed phone received a push"
    );
    assert!(!next_id.is_empty());
    let records = harness.store().records().expect("records");
    assert!(
        records
            .iter()
            .all(|record| record.get("type").and_then(Json::as_str) != Some("approval.decided"))
    );
}
