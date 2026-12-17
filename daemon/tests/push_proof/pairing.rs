use ed25519_dalek::SigningKey;
use hutch_daemon::json::{self, Json};
use hutch_daemon::push::{PairingError, PairingSessions};

use crate::harness::{APPROVAL_SCRIPT, Harness};
use crate::harness_support::hex;

const TOKEN: &str = "fake-device-token-0001";

fn code(value: &Json) -> &str {
    value.get("code").and_then(Json::as_str).unwrap_or("")
}

fn create_session(harness: &Harness) -> (String, String) {
    let (status, session) = harness.post("/v1/pairing/sessions", None, "");
    assert_eq!(status, 201, "{session}");
    let session_id = session
        .get("session_id")
        .and_then(Json::as_str)
        .expect("session id")
        .to_string();
    let code = session
        .get("code")
        .and_then(Json::as_str)
        .expect("code")
        .to_string();
    assert!(
        session
            .get("qr")
            .and_then(Json::as_str)
            .is_some_and(|qr| qr.starts_with("hutch-pairing-v1|http://127.0.0.1:")),
        "{session}"
    );
    (session_id, code)
}

fn complete_body(session_id: &str, code: &str, public_key: &str, name: &str) -> String {
    Json::object(vec![
        ("session_id", Json::string(session_id)),
        ("code", Json::string(code)),
        ("platform", Json::string("android")),
        ("token", Json::string(TOKEN)),
        ("public_key", Json::string(public_key)),
        ("device_name", Json::string(name)),
    ])
    .to_string()
}

fn signed_post(
    harness: &Harness,
    approval_id: &str,
    key: &str,
    decision: &str,
    headers: &[(String, String)],
) -> (u16, Json) {
    let borrowed: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let body = format!(r#"{{"decision":"{decision}"}}"#);
    harness.post_with_headers(
        &format!("/v1/approvals/{approval_id}/decision"),
        Some(key),
        &borrowed,
        &body,
    )
}

fn pending_proof(harness: &Harness, key: &str) -> String {
    let (status, approval) =
        harness.post("/v1/push/test", Some(key), r#"{"summary":"Pairing proof"}"#);
    assert_eq!(status, 201, "{approval}");
    approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string()
}

#[test]
fn expired_pairing_code_is_rejected_by_name() {
    let sessions = PairingSessions::new();
    let view = sessions.create(0).expect("session");
    let error = sessions
        .consume(&view.session_id, &view.code)
        .expect_err("expired session");
    assert_eq!(error, PairingError::SessionExpired);
    assert_eq!(error.code(), "pairing_session_expired");
    let again = sessions
        .consume(&view.session_id, &view.code)
        .expect_err("expired session stays dead");
    assert_eq!(again, PairingError::SessionUsed);
}

#[test]
fn pairing_wrong_and_reused_code_are_refused() {
    let harness = Harness::new("pair-reuse", APPROVAL_SCRIPT);
    let (session_id, session_code) = create_session(&harness);
    let public_key = hex(SigningKey::from_bytes(&[11u8; 32])
        .verifying_key()
        .as_bytes());
    let bad = complete_body(&session_id, "WRONGCODE0", &public_key, "Phone");
    let (status, refused) = harness.post("/v1/pairing/complete", None, &bad);
    assert_eq!(status, 403, "{refused}");
    assert_eq!(code(&refused), "pairing_code_invalid");
    let good = complete_body(&session_id, &session_code, &public_key, "Kevin's A36");
    let (status, paired) = harness.post("/v1/pairing/complete", None, &good);
    assert_eq!(status, 200, "{paired}");
    assert_eq!(paired.get("paired").and_then(Json::as_bool), Some(true));
    assert_eq!(
        paired.get("name").and_then(Json::as_str),
        Some("Kevin's A36")
    );
    assert!(paired.get("paired_at").and_then(Json::as_str).is_some());
    assert!(!paired.to_string().contains(TOKEN), "token echoed");
    assert!(!paired.to_string().contains(&public_key), "key echoed");
    let (status, reused) = harness.post("/v1/pairing/complete", None, &good);
    assert_eq!(status, 409, "{reused}");
    assert_eq!(code(&reused), "pairing_session_used");
    let listed = harness.get_ok("/v1/pairing/devices");
    assert_eq!(listed.as_array().expect("paired").len(), 1);
    let registry =
        std::fs::read_to_string(harness.app_data().join("push/devices.json")).expect("registry");
    assert!(registry.contains(&public_key));
}

#[test]
fn pairing_code_locks_after_five_wrong_attempts() {
    let harness = Harness::new("pair-lock", APPROVAL_SCRIPT);
    let (session_id, session_code) = create_session(&harness);
    let public_key = hex(SigningKey::from_bytes(&[12u8; 32])
        .verifying_key()
        .as_bytes());
    for attempt in 1..=4 {
        let bad = complete_body(&session_id, "WRONGCODE0", &public_key, "Phone");
        let (status, refused) = harness.post("/v1/pairing/complete", None, &bad);
        assert_eq!(status, 403, "attempt {attempt}: {refused}");
        assert_eq!(code(&refused), "pairing_code_invalid");
    }
    let bad = complete_body(&session_id, "WRONGCODE0", &public_key, "Phone");
    let (status, locked) = harness.post("/v1/pairing/complete", None, &bad);
    assert_eq!(status, 403, "{locked}");
    assert_eq!(code(&locked), "pairing_session_locked");
    let good = complete_body(&session_id, &session_code, &public_key, "Phone");
    let (status, still) = harness.post("/v1/pairing/complete", None, &good);
    assert_eq!(status, 403, "{still}");
    assert_eq!(code(&still), "pairing_session_locked");
}

#[test]
fn pairing_qr_payload_round_trips_and_rejects_tampering() {
    let harness = Harness::new("pair-qr", APPROVAL_SCRIPT);
    let (status, session) = harness.post("/v1/pairing/sessions", None, "");
    assert_eq!(status, 201, "{session}");
    let payload = session.get("qr").and_then(Json::as_str).expect("qr");
    assert!(!payload.contains(crate::harness_support::TOKEN));
    let (base, session_id, pairing_code) =
        hutch_daemon::push::parse_qr_payload(payload).expect("parse qr");
    assert_eq!(base, format!("http://127.0.0.1:{}", harness.port));
    assert_eq!(
        session_id,
        session.get("session_id").and_then(Json::as_str).unwrap()
    );
    assert_eq!(
        pairing_code,
        session.get("code").and_then(Json::as_str).unwrap()
    );
    assert!(hutch_daemon::push::parse_qr_payload("hutch-pairing-v1|bad").is_err());
    let parsed = json::parse("{}").expect("json");
    assert_eq!(parsed, Json::Object(Vec::new()));
}

#[path = "pairing_signing.rs"]
mod signing;
