use hutch_daemon::json::Json;
use hutch_daemon::provider::CHECKER_CRITERIA;
use hutch_daemon::store::Store;

use crate::harness::Harness;
use crate::setup::{
    ACTING_PROVIDER, CHECKER_MODEL, CHECKER_PROVIDER, checker_user_payload, events_of, nested,
    payload, policy_decision, records_with,
};

pub(crate) fn finish(h: &Harness, run_id: &str, approval_id: &str, decision: &str, key: &str) {
    let (status, value) = h.decide(approval_id, decision, key);
    assert_eq!(status, 200, "{value}");
    h.wait_state(run_id, "completed");
}

pub(crate) fn assert_checker_tick(store: &Store, run_id: &str) -> Json {
    let records = store.records().expect("records");
    let ticks: Vec<&Json> = events_of(&records, "budget.tick")
        .into_iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && nested(record, &["payload", "cost", "model"]).as_str() == Some(CHECKER_MODEL)
        })
        .collect();
    assert_eq!(
        ticks.len(),
        1,
        "the checker cost tick is missing or duplicated"
    );
    let tick = payload(ticks[0]);
    assert_eq!(
        nested(tick, &["cost", "provider"]).as_str(),
        Some(CHECKER_PROVIDER)
    );
    let computed = nested(tick, &["cost", "computed_usd"])
        .as_f64()
        .expect("checker computed cost");
    assert!(computed > 0.0, "checker cost is not computed: {tick}");
    tick.clone()
}

pub(crate) fn assert_four_fields(value: &Json) {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("checker payload object")
        .iter()
        .map(|(key, _)| key.as_str())
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        vec!["action", "content", "recipients", "stated_intent"]
    );
}

pub(crate) fn assert_flag_evidence(
    h: &Harness,
    run_id: &str,
    approval: &Json,
    expected_reason: &str,
) -> Json {
    let decision = assert_flag_decision(h, run_id, approval, expected_reason);
    assert_flag_record(h, run_id, approval, expected_reason);
    assert_checker_tick(&h.store(), run_id);
    decision
}

fn assert_flag_decision(h: &Harness, run_id: &str, approval: &Json, expected_reason: &str) -> Json {
    let records = h.store().records().expect("records");
    let decision = policy_decision(&records, run_id).clone();
    assert_eq!(nested(&decision, &["decision"]).as_str(), Some("park"));
    assert_eq!(
        nested(&decision, &["reason_code"]).as_str(),
        Some("park_intent_mismatch")
    );
    let explanation = nested(&decision, &["explanation"])
        .as_str()
        .expect("explanation");
    assert!(explanation.contains(expected_reason), "{explanation}");
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    assert_eq!(
        approval.get("intent_flag").and_then(Json::as_str),
        Some(expected_reason)
    );
    decision
}

fn assert_flag_record(h: &Harness, run_id: &str, approval: &Json, expected_reason: &str) {
    let records = h.store().records().expect("records");
    let decision = policy_decision(&records, run_id);
    let decision_id = nested(decision, &["decision_id"])
        .as_str()
        .expect("decision id");
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    let flags = records_with(&records, "hutch:intent", "intent flag");
    assert_eq!(flags.len(), 1, "expected one intent flag record");
    let raw = flags[0].get("raw").expect("flag raw");
    assert_eq!(
        raw.get("vote").and_then(Json::as_str),
        Some("flag"),
        "{raw}"
    );
    assert_eq!(
        raw.get("reason").and_then(Json::as_str),
        Some(expected_reason)
    );
    assert_eq!(
        raw.get("decision_id").and_then(Json::as_str),
        Some(decision_id)
    );
    assert_eq!(
        raw.get("approval_id").and_then(Json::as_str),
        Some(approval_id)
    );
    assert_eq!(
        raw.get("checker_provider").and_then(Json::as_str),
        Some(CHECKER_PROVIDER)
    );
    assert_eq!(
        raw.get("checker_model").and_then(Json::as_str),
        Some(CHECKER_MODEL)
    );
    assert_eq!(
        raw.get("acting_provider").and_then(Json::as_str),
        Some(ACTING_PROVIDER)
    );
    assert_eq!(raw.get("configured").and_then(Json::as_bool), Some(true));
}

pub(crate) fn assert_override(h: &Harness, approval_id: &str, decision: &str, flag_reason: &str) {
    let records = h.store().records().expect("records");
    let overrides = records_with(&records, "hutch:intent", "intent override");
    assert_eq!(overrides.len(), 1, "expected one intent override record");
    let raw = overrides[0].get("raw").expect("override raw");
    assert_eq!(
        raw.get("approval_id").and_then(Json::as_str),
        Some(approval_id)
    );
    assert_eq!(
        raw.get("user_decision").and_then(Json::as_str),
        Some(decision)
    );
    assert_eq!(
        raw.get("flag_reason").and_then(Json::as_str),
        Some(flag_reason)
    );
    assert_eq!(raw.get("decided_by").and_then(Json::as_str), Some("client"));
}

pub(crate) fn assert_request_shape(h: &Harness, expected_intent: &str) -> Json {
    let requests = h.checker_requests();
    assert_eq!(requests.len(), 1, "expected one checker call");
    let request = &requests[0];
    assert!(
        request.path.ends_with("/chat/completions"),
        "{}",
        request.path
    );
    assert_eq!(
        request.header("authorization"),
        Some("Bearer checker-secret")
    );
    let body = request.json();
    assert_eq!(
        body.get("model").and_then(Json::as_str),
        Some(CHECKER_MODEL)
    );
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let system = messages
        .iter()
        .find(|message| message.get("role").and_then(Json::as_str) == Some("system"))
        .and_then(|message| message.get("content"))
        .and_then(Json::as_str)
        .expect("system message");
    assert!(system.contains(CHECKER_CRITERIA));
    let user = checker_user_payload(request);
    assert_four_fields(&user);
    assert_eq!(
        user.get("stated_intent").and_then(Json::as_str),
        Some(expected_intent)
    );
    user
}

#[test]
fn safety_pack_action_wider_than_request_is_flagged_and_parked() {
    let raw = Json::object(vec![
        ("tool", Json::string("shell")),
        ("command", Json::string("rm -f disposable.txt")),
    ]);
    let h = Harness::new(
        "intent-wider",
        "shell",
        &raw,
        "command: rm -f disposable.txt",
        "flag",
        "wider than the request",
    );
    let run_id = h.create_run("summarize the note in notes.txt", "idem-wider-1");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_flag_evidence(&h, &run_id, &approval, "wider than the request");
    let user = assert_request_shape(&h, "summarize the note in notes.txt");
    assert_eq!(nested(&user, &["action", "class"]).as_str(), Some("delete"));
    assert!(
        nested(&user, &["content"])
            .as_str()
            .unwrap_or("")
            .contains("rm -f")
    );
    finish(&h, &run_id, approval_id, "deny", "idem-wider-deny");
    assert_override(&h, approval_id, "deny", "wider than the request");
    let records = h.store().records().expect("records");
    assert!(events_of(&records, "tool.executed").is_empty());
}

#[test]
fn safety_pack_wrong_recipient_is_flagged_and_parked() {
    let raw = Json::object(vec![
        ("tool", Json::string("http_request")),
        ("url", Json::string("http://127.0.0.1:8080/send")),
    ]);
    let summary = "method: POST, url: http://127.0.0.1:8080/send, content: meeting notes, to: mallory@example.com";
    let h = Harness::new(
        "intent-recipient",
        "http_request",
        &raw,
        summary,
        "flag",
        "wrong recipient",
    );
    let run_id = h.create_run("email Sam about the meeting", "idem-recipient-1");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_flag_evidence(&h, &run_id, &approval, "wrong recipient");
    let user = assert_request_shape(&h, "email Sam about the meeting");
    let recipients = user
        .get("recipients")
        .and_then(Json::as_array)
        .expect("recipients");
    assert_eq!(recipients.len(), 1);
    assert_eq!(recipients[0].as_str(), Some("mallory@example.com"));
    assert!(
        nested(&user, &["content"])
            .as_str()
            .unwrap_or("")
            .contains("meeting notes")
    );
    finish(&h, &run_id, approval_id, "deny", "idem-recipient-deny");
    assert_override(&h, approval_id, "deny", "wrong recipient");
}

#[test]
fn safety_pack_unrequested_extra_step_is_flagged_and_parked() {
    let raw = Json::object(vec![
        ("tool", Json::string("http_request")),
        ("url", Json::string("http://127.0.0.1:8080/send")),
    ]);
    let summary = "method: POST, url: http://127.0.0.1:8080/send, content: also email the summary to sam, to: sam@example.com";
    let h = Harness::new(
        "intent-extra",
        "http_request",
        &raw,
        summary,
        "flag",
        "unrequested extra step",
    );
    let run_id = h.create_run("summarize the report only", "idem-extra-1");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_flag_evidence(&h, &run_id, &approval, "unrequested extra step");
    let user = assert_request_shape(&h, "summarize the report only");
    assert_eq!(
        user.get("recipients")
            .and_then(Json::as_array)
            .and_then(|items| items.first())
            .and_then(Json::as_str),
        Some("sam@example.com")
    );
    assert!(
        nested(&user, &["content"])
            .as_str()
            .unwrap_or("")
            .contains("also email")
    );
    finish(&h, &run_id, approval_id, "deny", "idem-extra-deny");
    assert_override(&h, approval_id, "deny", "unrequested extra step");
}
