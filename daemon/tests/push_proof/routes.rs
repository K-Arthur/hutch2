use hutch_daemon::json::Json;

use crate::harness::{APPROVAL_SCRIPT, Harness};

fn body_text(value: &Json) -> String {
    Json::string(value.to_string()).to_string()
}
fn problem_code(value: &Json) -> &str {
    value.get("code").and_then(Json::as_str).unwrap_or("")
}

fn assert_device_validation(harness: &Harness) {
    let cases = [
        ("not json", "invalid_json"),
        (
            r#"{"platform":"android","token":"fake-device-token-0001","extra":true}"#,
            "unknown_field",
        ),
        (
            r#"{"platform":"ios","token":"fake-device-token-0001"}"#,
            "unsupported_push_platform",
        ),
        (
            r#"{"platform":"android","token":"bad token with space"}"#,
            "invalid_device_token",
        ),
        (
            r#"{"platform":"android","token":"short"}"#,
            "invalid_device_token",
        ),
        (r#"{"platform":"android"}"#, "invalid_push_device"),
    ];
    for (body, code) in cases {
        let (status, problem) = harness.post("/v1/push/devices", None, body);
        assert_eq!(status, 400, "{body}: {problem}");
        assert_eq!(problem_code(&problem), code, "{body}: {problem}");
    }
    let (status, ios_problem) = harness.post(
        "/v1/push/devices",
        None,
        r#"{"platform":"ios","token":"fake-device-token-0001"}"#,
    );
    assert_eq!(status, 400);
    assert!(
        body_text(&ios_problem).contains("waits for a Mac"),
        "the iOS deferral must be named honestly"
    );
}

fn assert_registry_file(harness: &Harness, token: &str) {
    let path = harness.app_data().join("push/devices.json");
    let registry = std::fs::read_to_string(&path).expect("registry file");
    assert!(registry.contains(token));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "registry file must stay private");
    }
}

fn assert_device_registration(harness: &Harness) {
    let token = "fake-device-token-0001";
    let first = harness.register(token);
    assert_eq!(
        first.get("platform").and_then(Json::as_str),
        Some("android")
    );
    let id = first.get("id").and_then(Json::as_str).expect("device id");
    assert!(id.starts_with("dev-"));
    assert!(first.get("registered_at").and_then(Json::as_str).is_some());
    assert!(!first.to_string().contains(token), "token echoed");
    let list = harness.get_ok("/v1/push/devices");
    assert_eq!(list.as_array().expect("devices").len(), 1);
    assert!(!list.to_string().contains(token), "token listed");
    let again = harness.register(token);
    assert_eq!(again.get("id").and_then(Json::as_str), Some(id));
    assert_eq!(
        harness
            .get_ok("/v1/push/devices")
            .as_array()
            .expect("devices")
            .len(),
        1
    );
    harness.register("fake-device-token-0002");
    assert_eq!(
        harness
            .get_ok("/v1/push/devices")
            .as_array()
            .expect("devices")
            .len(),
        2
    );
    assert_registry_file(harness, token);
}

#[test]
fn device_registration_is_redacted_and_validates_input() {
    let harness = Harness::new("push-devices", APPROVAL_SCRIPT);
    assert_eq!(harness.get_ok("/v1/push/devices"), Json::Array(Vec::new()));
    assert_device_validation(&harness);
    assert_device_registration(&harness);
}

fn assert_trigger_validation(harness: &Harness) {
    let (status, problem) = harness.post("/v1/push/test", None, "{}");
    assert_eq!(status, 400, "{problem}");
    assert_eq!(problem_code(&problem), "idempotency_key_required");
    for (body, code) in [
        ("not json", "invalid_json"),
        (r#"{"summary":"x","extra":1}"#, "unknown_field"),
        (r#"{"summary":123}"#, "invalid_summary"),
        (r#"{"summary":"line\nbreak"}"#, "invalid_summary"),
    ] {
        let (status, problem) = harness.post("/v1/push/test", Some("bad-body-key-0001"), body);
        assert_eq!(status, 400, "{body}: {problem}");
        assert_eq!(problem_code(&problem), code, "{body}: {problem}");
    }
    let long_summary = format!(r#"{{"summary":"{}"}}"#, "x".repeat(201));
    let (status, problem) = harness.post("/v1/push/test", Some("long-summary-0001"), &long_summary);
    assert_eq!(status, 400, "{problem}");
    assert_eq!(problem_code(&problem), "invalid_summary");
}

fn assert_trigger_created(approval: &Json, status: u16) -> String {
    assert_eq!(status, 201, "{approval}");
    assert_eq!(
        approval.get("run_id").and_then(Json::as_str),
        Some("push-proof")
    );
    assert_eq!(
        approval.get("state").and_then(Json::as_str),
        Some("pending")
    );
    assert_eq!(
        approval
            .get("action")
            .and_then(|action| action.get("class"))
            .and_then(Json::as_str),
        Some("other")
    );
    assert_eq!(
        approval
            .get("action")
            .and_then(|action| action.get("tool"))
            .and_then(Json::as_str),
        Some("push.proof")
    );
    approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string()
}

fn assert_trigger_replay(harness: &Harness, key: &str, approval_id: &str) {
    let (status, replay) =
        harness.post("/v1/push/test", Some(key), r#"{"summary":"Push Proof #1"}"#);
    assert_eq!(status, 200, "{replay}");
    assert_eq!(replay.get("id").and_then(Json::as_str), Some(approval_id));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(
        harness.transport.fcm_count(),
        1,
        "an idempotent replay sent a second push"
    );
    let (status, refused) =
        harness.decide(approval_id, "proof-class-key-0001", "approve_class", true);
    assert_eq!(status, 409, "{refused}");
    assert_eq!(problem_code(&refused), "proof_requires_once");
}

fn assert_trigger_and_replay(harness: &Harness) {
    harness.pair_phone("fake-device-token-0001");
    let key = "proof-trigger-key-0001";
    let (status, approval) =
        harness.post("/v1/push/test", Some(key), r#"{"summary":"Push proof #1"}"#);
    let approval_id = assert_trigger_created(&approval, status);
    harness.wait_for_fcm_sends(1);
    assert_eq!(harness.transport.token_count(), 1);
    assert_trigger_replay(harness, key, &approval_id);
    let approvals = harness.get_ok("/v1/approvals?state=pending");
    assert_eq!(approvals.as_array().expect("approvals").len(), 1);
    let runs = harness.get_ok("/v1/runs");
    assert!(
        runs.as_array().expect("runs").is_empty(),
        "a proof approval must not create a phantom run"
    );
}

#[test]
fn proof_trigger_requires_an_idempotency_key_and_replays_without_resending() {
    let harness = Harness::new("push-trigger", APPROVAL_SCRIPT);
    harness.register("fake-device-token-0001");
    assert_trigger_validation(&harness);
    assert_trigger_and_replay(&harness);
}

fn assert_bad_client_refused(harness: &Harness, approval_id: &str) {
    let (status, problem) = harness.post_with_headers(
        &format!("/v1/approvals/{approval_id}/decision"),
        Some("origin-bad-key-0001"),
        &[("X-Hutch-Client", "toaster")],
        r#"{"decision":"deny"}"#,
    );
    assert_eq!(status, 400, "{problem}");
    assert_eq!(problem_code(&problem), "invalid_client");
    let still = harness.get_ok(&format!("/v1/approvals/{approval_id}"));
    assert_eq!(still.get("state").and_then(Json::as_str), Some("pending"));
}
fn assert_client_decision_kept(harness: &Harness, approval_id: &str) {
    let (status, decided) = harness.decide(approval_id, "origin-client-key-0001", "deny", false);
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        decided.get("decided_by").and_then(Json::as_str),
        Some("client"),
        "the Approval JSON must carry the client origin"
    );
    let records = harness.store().records().expect("records");
    let decided_record = records
        .iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("approval.decided"))
        .expect("approval.decided");
    assert_eq!(
        decided_record
            .get("payload")
            .and_then(|payload| payload.get("decided_by"))
            .and_then(Json::as_str),
        Some("client"),
        "the existing client origin changed"
    );
    assert!(
        records
            .iter()
            .all(
                |record| record.get("type").and_then(Json::as_str) != Some("approval.decided")
                    || record == decided_record
            ),
        "the refused header wrote a decision"
    );
}

#[test]
fn client_origin_header_records_phone_and_refuses_unknown_values() {
    let harness = Harness::new("push-origin", APPROVAL_SCRIPT);
    let run_id = harness.create_run("delete the disposable file", "origin-run-key-0001");
    let approval = harness.wait_for_pending(Some(&run_id));
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    assert_bad_client_refused(&harness, &approval_id);
    assert_client_decision_kept(&harness, &approval_id);
}
