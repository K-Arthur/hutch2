use std::time::Instant;

use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::http::HttpRequest;

use crate::harness::{APPROVAL_SCRIPT, Harness};

const DEVICE_TOKEN: &str = "fake-device-token-0001";
const PROMPT: &str = "SECRET-PROMPT-TEXT delete the disposable file";

fn fcm_message(request: &HttpRequest) -> Json {
    let body = request.body.as_deref().expect("FCM body");
    json::parse(body).expect("FCM JSON")
}

fn fcm_data(message: &Json) -> &Json {
    message
        .get("message")
        .and_then(|value| value.get("data"))
        .expect("FCM data")
}

fn data_text<'a>(data: &'a Json, key: &str) -> &'a str {
    data.get(key).and_then(Json::as_str).unwrap_or("")
}

fn decided_records(records: &[Json]) -> Vec<&Json> {
    records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("approval.decided"))
        .collect()
}

fn assert_fcm_request(request: &HttpRequest) {
    assert_eq!(request.method, "POST");
    assert_eq!(
        request.url,
        "https://fcm.googleapis.com/v1/projects/hutch-test/messages:send"
    );
    assert!(
        request
            .headers
            .iter()
            .any(|(name, value)| name == "Authorization" && value == "Bearer test-access-token")
    );
    assert!(
        request
            .headers
            .iter()
            .all(|(_, value)| !value.contains(DEVICE_TOKEN))
    );
}

fn assert_payload(message: &Json, approval_id: &str) {
    let text = message.to_string();
    assert!(!text.contains(PROMPT), "prompt leaked into push payload");
    assert!(!text.contains("SECRET-TARGET-VALUE"));
    let inner = message.get("message").expect("message");
    assert_eq!(
        inner.get("token").and_then(Json::as_str),
        Some(DEVICE_TOKEN)
    );
    let notification = inner.get("notification").expect("notification");
    let title = notification
        .get("title")
        .and_then(Json::as_str)
        .expect("title");
    let body = notification
        .get("body")
        .and_then(Json::as_str)
        .expect("body");
    assert!(title.contains("test"), "{title}");
    assert!(body.contains("delete"), "{body}");
    assert!(body.contains("rm -f disposable.txt"), "{body}");
    let data = fcm_data(message);
    assert_eq!(data_text(data, "kind"), "hutch_approval");
    assert_eq!(data_text(data, "approval_id"), approval_id);
    assert_eq!(data_text(data, "bot_id"), "test");
    assert_eq!(data_text(data, "action_class"), "delete");
    assert!(data_text(data, "summary").contains("rm -f disposable.txt"));
    assert_eq!(data_text(data, "action_approve"), "approve_once");
    assert_eq!(data_text(data, "action_deny"), "deny");
    assert_eq!(data_text(data, "action_type_id"), "hutch-approval");
    assert_eq!(
        inner
            .get("android")
            .and_then(|value| value.get("priority"))
            .and_then(Json::as_str),
        Some("high")
    );
}

fn assert_phone_decision(records: &[Json]) {
    let decided = decided_records(records);
    assert_eq!(decided.len(), 1);
    assert_eq!(
        decided[0]
            .get("payload")
            .and_then(|payload| payload.get("decided_by"))
            .and_then(Json::as_str),
        Some("phone")
    );
}

#[test]
fn parked_approval_sends_fcm_with_bot_class_summary_and_no_secrets() {
    let harness = Harness::new("push-delivery", APPROVAL_SCRIPT);
    harness.register(DEVICE_TOKEN);
    let run_id = harness.create_run(PROMPT, "push-run-key-0001");
    let approval = harness.wait_for_pending(Some(&run_id));
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    harness.wait_for_fcm_sends(1);
    let requests = harness.transport.fcm_requests();
    assert_fcm_request(&requests[0]);
    let message = fcm_message(&requests[0]);
    assert_payload(&message, &approval_id);

    let (status, decided) = harness.decide(
        &approval_id,
        "phone-decision-key-0001",
        "approve_once",
        true,
    );
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        decided.get("state").and_then(Json::as_str),
        Some("approved")
    );
    harness.wait_for_run_state(&run_id, "completed");
    let records = harness.store().records().expect("records");
    assert_phone_decision(&records);
    assert_eq!(harness.transport.fcm_count(), 1, "decision sent a push");
}

fn run_iteration(harness: &Harness, index: usize) -> (String, String) {
    let key = format!("proof-loop-key-{index:04}");
    let summary = format!(r#"{{"summary":"Push proof {index}/10"}}"#);
    let (status, approval) = harness.post("/v1/push/test", Some(&key), &summary);
    assert_eq!(status, 201, "{index}: {approval}");
    let id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    harness.wait_for_fcm_sends(index);
    let request = &harness.transport.fcm_requests()[index - 1];
    let message = fcm_message(request);
    let data = fcm_data(&message);
    assert_eq!(data_text(data, "approval_id"), id);
    assert_eq!(data_text(data, "bot_id"), "proof");
    assert_eq!(data_text(data, "summary"), format!("Push proof {index}/10"));
    let decision = if index.is_multiple_of(2) {
        "deny"
    } else {
        "approve_once"
    };
    let decision_key = format!("proof-decision-key-{index:04}");
    let (status, decided) = harness.decide(&id, &decision_key, decision, true);
    assert_eq!(status, 200, "{index}: {decided}");
    let expected = if decision == "deny" {
        "denied"
    } else {
        "approved"
    };
    assert_eq!(decided.get("state").and_then(Json::as_str), Some(expected));
    (id, decision_key)
}

fn assert_late_decision_refused(harness: &Harness, approval_id: &str) {
    let (status, refused) = harness.decide(approval_id, "late-decision-key-0001", "deny", true);
    assert_eq!(status, 409, "a late decision was accepted: {refused}");
    assert_eq!(
        refused.get("code").and_then(Json::as_str),
        Some("approval_decision_failed")
    );
    assert!(
        refused
            .get("message")
            .and_then(Json::as_str)
            .is_some_and(|message| message.contains("already approved")),
        "{refused}"
    );
    let records = harness.store().records().expect("records");
    let decided = decided_records(&records);
    assert_eq!(decided.len(), 10, "refusal wrote a second decision");
    for record in &decided {
        assert_eq!(
            record
                .get("payload")
                .and_then(|payload| payload.get("decided_by"))
                .and_then(Json::as_str),
            Some("phone")
        );
    }
    let approvals = harness.get_ok("/v1/approvals");
    let items = approvals.as_array().expect("approvals");
    assert_eq!(items.len(), 10);
    assert!(items.iter().all(|item| {
        matches!(
            item.get("state").and_then(Json::as_str),
            Some("approved" | "denied")
        )
    }));
}

#[test]
fn ten_of_ten_proof_loop_and_late_decisions_are_refused() {
    let harness = Harness::new("push-ten", APPROVAL_SCRIPT);
    harness.register(DEVICE_TOKEN);
    let started = Instant::now();
    let mut results = Vec::new();
    for index in 1..=10 {
        results.push(run_iteration(&harness, index));
    }
    let elapsed = started.elapsed();
    eprintln!("ten-of-ten simulated FCM loop completed in {elapsed:?}");
    assert!(
        elapsed < std::time::Duration::from_secs(10),
        "the ten-of-ten loop took {elapsed:?}"
    );
    assert_eq!(harness.transport.token_count(), 1, "token was not cached");
    assert_eq!(harness.transport.fcm_count(), 10);
    let (first_id, first_key) = &results[0];
    let (status, replay) = harness.decide(first_id, first_key, "approve_once", true);
    assert_eq!(status, 200, "{replay}");
    assert_eq!(replay.get("state").and_then(Json::as_str), Some("approved"));
    assert_late_decision_refused(&harness, first_id);
}
