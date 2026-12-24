use ed25519_dalek::SigningKey;
use hutch_daemon::json::Json;

use crate::harness::{APPROVAL_SCRIPT, Harness};
use crate::harness_support::hex;

const TOKEN: &str = "fake-device-token-events";

struct PairingSetup {
    session_id: String,
    code: String,
    expires_at: String,
    device_id: String,
}

#[test]
fn pairing_routes_write_contracted_events_without_secret_material() {
    let harness = Harness::new("pair-events", APPROVAL_SCRIPT);
    let public_key = hex(SigningKey::from_bytes(&[21u8; 32])
        .verifying_key()
        .as_bytes());
    let setup = pair_and_remove(&harness, &public_key);
    let records = harness.store().records().expect("records");
    let events = pairing_events(&records);
    assert_pairing_envelopes(&events);
    assert_pairing_payloads(&events, &setup);
    assert_no_secret_material(&records, &public_key, &setup.code);
}

fn pair_and_remove(harness: &Harness, public_key: &str) -> PairingSetup {
    let (status, session) = harness.post("/v1/pairing/sessions", None, "");
    assert_eq!(status, 201, "{session}");
    let session_id = session
        .get("session_id")
        .and_then(Json::as_str)
        .expect("session id");
    let code = session.get("code").and_then(Json::as_str).expect("code");
    let expires_at = session
        .get("expires_at")
        .and_then(Json::as_str)
        .expect("expires_at");
    let body = Json::object(vec![
        ("session_id", Json::string(session_id)),
        ("code", Json::string(code)),
        ("platform", Json::string("android")),
        ("token", Json::string(TOKEN)),
        ("public_key", Json::string(public_key)),
        ("device_name", Json::string("Kevin's A36")),
    ])
    .to_string();
    let (status, paired) = harness.post("/v1/pairing/complete", None, &body);
    assert_eq!(status, 200, "{paired}");
    let device_id = paired.get("id").and_then(Json::as_str).expect("device id");
    let (status, removed) = harness.delete_ok(&format!("/v1/pairing/devices/{device_id}"));
    assert_eq!(status, 200, "{removed}");
    PairingSetup {
        session_id: session_id.to_string(),
        code: code.to_string(),
        expires_at: expires_at.to_string(),
        device_id: device_id.to_string(),
    }
}

fn pairing_events(records: &[Json]) -> Vec<Json> {
    records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("pairing"))
        .cloned()
        .collect()
}

fn assert_pairing_envelopes(events: &[Json]) {
    assert_eq!(events.len(), 3, "{events:?}");
    for record in events {
        assert_eq!(
            record.get("schema_version").and_then(Json::as_str),
            Some(hutch_daemon::store::SCHEMA_VERSION)
        );
        assert!(record.get("run_id").is_none() && record.get("run_seq").is_none());
        let source = record.get("source").expect("source");
        assert_eq!(source.get("kind").and_then(Json::as_str), Some("hutch"));
        assert_eq!(source.get("ref").and_then(Json::as_str), Some("hutch:push"));
    }
}

fn assert_pairing_payloads(events: &[Json], setup: &PairingSetup) {
    let created = payload(events, "session_created");
    assert_eq!(
        created.get("session_id").and_then(Json::as_str),
        Some(setup.session_id.as_str())
    );
    assert_eq!(
        created.get("expires_at").and_then(Json::as_str),
        Some(setup.expires_at.as_str())
    );
    let paired_event = payload(events, "paired");
    assert_eq!(
        paired_event.get("device_id").and_then(Json::as_str),
        Some(setup.device_id.as_str())
    );
    assert_eq!(
        paired_event.get("platform").and_then(Json::as_str),
        Some("android")
    );
    assert_eq!(
        paired_event.get("device_name").and_then(Json::as_str),
        Some("Kevin's A36")
    );
    assert!(
        paired_event
            .get("paired_at")
            .and_then(Json::as_str)
            .is_some_and(|value| !value.is_empty())
    );
    let removed_event = payload(events, "device_removed");
    assert_eq!(
        removed_event.get("device_id").and_then(Json::as_str),
        Some(setup.device_id.as_str())
    );
}

fn assert_no_secret_material(records: &[Json], public_key: &str, code: &str) {
    let serialized = Json::Array(records.to_vec()).to_string();
    assert!(!serialized.contains(TOKEN), "pairing store leaked token");
    assert!(
        !serialized.contains(public_key),
        "pairing store leaked public key"
    );
    assert!(!serialized.contains(code), "pairing store leaked code");
    assert!(!serialized.contains("hutch-pairing-v1"));
}

fn payload<'a>(events: &'a [Json], kind: &str) -> &'a Json {
    events
        .iter()
        .find_map(|record| {
            let payload = record.get("payload")?;
            (payload.get("event").and_then(Json::as_str) == Some(kind)).then_some(payload)
        })
        .unwrap_or_else(|| panic!("missing pairing event {kind}"))
}
