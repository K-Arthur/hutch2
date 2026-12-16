use hutch_daemon::json::Json;

use crate::harness::Harness;
use crate::setup::{
    ACTING_PROVIDER, CHECKER_MODEL, CHECKER_PROVIDER, checker_user_payload, events_of, nested,
    payload, policy_decision, records_with, thread_rule_body,
};

const RECIPIENT: &str = "sam@example.com";
const SUMMARY: &str =
    "method: POST, url: http://127.0.0.1:8080/send, content: thanks sam, to: sam@example.com";

fn send_harness(name: &str, vote: &str, reason: &str) -> Harness {
    let raw = Json::object(vec![
        ("tool", Json::string("http_request")),
        ("url", Json::string("http://127.0.0.1:8080/send")),
    ]);
    Harness::new(name, "http_request", &raw, SUMMARY, vote, reason)
}

fn create_thread_rule(h: &Harness, key: &str) -> String {
    let body = thread_rule_body(RECIPIENT, &h.future(3_600));
    let (status, value) = h.post("/v1/standing-rules", Some(key), &body);
    assert_eq!(status, 201, "{value}");
    value
        .get("id")
        .and_then(Json::as_str)
        .expect("rule id")
        .to_string()
}

fn rules(h: &Harness) -> Json {
    h.get_ok("/v1/standing-rules")
}

fn assert_rule_uses(h: &Harness, rule_id: &str) -> u64 {
    let listed = rules(h);
    listed
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Json::as_str) == Some(rule_id))
        })
        .and_then(|item| item.get("uses_used"))
        .and_then(Json::as_u64)
        .expect("rule uses_used")
}

fn assert_vote_record(records: &[Json], run_id: &str, vote: &str, reason: &str) -> String {
    let decision = policy_decision(records, run_id);
    let decision_id = nested(decision, &["decision_id"])
        .as_str()
        .expect("decision id")
        .to_string();
    let expected_reason = match vote {
        "allow" => "intent check",
        "flag" => "intent flag",
        _ => "intent check unavailable",
    };
    let records = records_with(records, "hutch:intent", expected_reason);
    assert_eq!(records.len(), 1, "expected one {expected_reason} record");
    let raw = records[0].get("raw").expect("raw");
    assert_eq!(raw.get("vote").and_then(Json::as_str), Some(vote));
    assert_eq!(raw.get("reason").and_then(Json::as_str), Some(reason));
    assert_eq!(
        raw.get("decision_id").and_then(Json::as_str),
        Some(decision_id.as_str())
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
    decision_id
}

fn assert_checker_tick(records: &[Json], run_id: &str) {
    let ticks: Vec<&Json> = events_of(records, "budget.tick")
        .into_iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && nested(record, &["payload", "cost", "model"]).as_str() == Some(CHECKER_MODEL)
        })
        .collect();
    assert_eq!(ticks.len(), 1, "checker budget tick missing");
    assert_eq!(
        nested(payload(ticks[0]), &["cost", "provider"]).as_str(),
        Some(CHECKER_PROVIDER)
    );
    assert!(
        nested(payload(ticks[0]), &["cost", "computed_usd"])
            .as_f64()
            .is_some()
    );
}

#[test]
fn thread_reply_send_under_a_standing_rule_passes_and_is_receipted_and_counted() {
    let h = send_harness("intent-thread-allow", "allow", "matches the reply request");
    let rule_id = create_thread_rule(&h, "idem-thread-rule-allow");
    let run_id = h.create_run("reply to Sam with thanks", "idem-thread-allow-run");
    h.wait_state(&run_id, "completed");
    let store = h.store();
    let records = store.records().expect("records");
    let decision = policy_decision(&records, &run_id);
    assert_eq!(nested(decision, &["decision"]).as_str(), Some("allow"));
    assert_eq!(
        nested(decision, &["reason_code"]).as_str(),
        Some("allowed_by_standing_rule")
    );
    assert_eq!(
        nested(decision, &["matched_rule", "id"]).as_str(),
        Some(rule_id.as_str())
    );
    let decision_id = assert_vote_record(&records, &run_id, "allow", "matches the reply request");
    assert!(records_with(&records, "hutch:intent", "intent flag").is_empty());
    assert_checker_tick(&records, &run_id);
    assert!(events_of(&records, "approval.requested").is_empty());
    let executed = events_of(&records, "tool.executed");
    assert_eq!(executed.len(), 1, "the allowed reply was not executed");
    let receipt = nested(executed[0], &["payload", "receipt"]);
    assert_eq!(
        receipt.get("kind").and_then(Json::as_str),
        Some("execution")
    );
    assert_eq!(
        receipt.get("outcome").and_then(Json::as_str),
        Some("executed")
    );
    assert_eq!(
        receipt.get("source_form").and_then(Json::as_str),
        Some("embedded")
    );
    assert_eq!(
        receipt.get("tool_call_id").and_then(Json::as_str),
        Some("call-1")
    );
    let used: Vec<&Json> = events_of(&records, "standing_rule")
        .into_iter()
        .filter(|record| payload(record).get("event").and_then(Json::as_str) == Some("used"))
        .collect();
    assert_eq!(used.len(), 1, "the rule use was not recorded");
    assert_eq!(
        payload(used[0]).get("rule_id").and_then(Json::as_str),
        Some(rule_id.as_str())
    );
    assert_eq!(
        payload(used[0]).get("decision_id").and_then(Json::as_str),
        Some(decision_id.as_str())
    );
    assert_eq!(assert_rule_uses(&h, &rule_id), 1);
    assert_thread_request(&h);
}

fn assert_thread_request(h: &Harness) {
    let requests = h.checker_requests();
    assert_eq!(requests.len(), 1);
    let user = checker_user_payload(&requests[0]);
    assert_eq!(
        user.get("stated_intent").and_then(Json::as_str),
        Some("reply to Sam with thanks")
    );
    assert_eq!(
        user.get("recipients")
            .and_then(Json::as_array)
            .and_then(|items| items.first())
            .and_then(Json::as_str),
        Some(RECIPIENT)
    );
}

fn assert_thread_park(h: &Harness, run_id: &str, approval: &Json, reason: &str) {
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    let records = h.store().records().expect("records");
    let decision = policy_decision(&records, run_id);
    assert_eq!(nested(decision, &["decision"]).as_str(), Some("park"));
    assert_eq!(
        nested(decision, &["reason_code"]).as_str(),
        Some("park_intent_mismatch")
    );
    assert!(
        nested(decision, &["explanation"])
            .as_str()
            .unwrap_or("")
            .contains(reason)
    );
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    assert_eq!(
        approval.get("intent_flag").and_then(Json::as_str),
        Some(reason)
    );
    let raw = records_with(&records, "hutch:intent", "intent flag")[0]
        .get("raw")
        .expect("flag raw")
        .clone();
    assert_eq!(
        raw.get("approval_id").and_then(Json::as_str),
        Some(approval_id)
    );
    assert_eq!(raw.get("vote").and_then(Json::as_str), Some("flag"));
    assert_eq!(raw.get("reason").and_then(Json::as_str), Some(reason));
    assert!(events_of(&records, "tool.executed").is_empty());
    assert_checker_tick(&records, run_id);
}

#[test]
fn thread_reply_mismatch_is_flagged_parked_and_never_sent() {
    let h = send_harness(
        "intent-thread-flag",
        "flag",
        "does not match the reply asked for",
    );
    let rule_id = create_thread_rule(&h, "idem-thread-rule-flag");
    let run_id = h.create_run("reply to Sam with thanks", "idem-thread-flag-run");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    assert_thread_park(&h, &run_id, &approval, "does not match the reply asked for");
    assert_eq!(assert_rule_uses(&h, &rule_id), 0);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    let (status, decided) = h.decide(approval_id, "deny", "idem-thread-flag-deny");
    assert_eq!(status, 200, "{decided}");
    h.wait_state(&run_id, "completed");
    let records = h.store().records().expect("records");
    assert!(events_of(&records, "tool.executed").is_empty());
    assert_eq!(assert_rule_uses(&h, &rule_id), 0);
    let overrides = records_with(&records, "hutch:intent", "intent override");
    assert_eq!(overrides.len(), 1);
    assert_eq!(
        overrides[0]
            .get("raw")
            .and_then(|raw| raw.get("user_decision"))
            .and_then(Json::as_str),
        Some("deny")
    );
}

fn assert_unavailable_thread(
    h: &Harness,
    run_id: &str,
    approval: &Json,
    rule_id: &str,
    expected_explanation: &str,
    expected_raw: &str,
    configured: bool,
) {
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    let records = h.store().records().expect("records");
    let decision = policy_decision(&records, run_id);
    assert_eq!(
        nested(decision, &["reason_code"]).as_str(),
        Some("park_intent_mismatch")
    );
    assert_eq!(
        nested(decision, &["matched_rule", "id"]).as_str(),
        Some(rule_id)
    );
    assert!(
        nested(decision, &["explanation"])
            .as_str()
            .unwrap_or("")
            .contains(expected_explanation)
    );
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    let unavailable = records_with(&records, "hutch:intent", "intent check unavailable");
    assert_eq!(unavailable.len(), 1);
    let raw = unavailable[0].get("raw").expect("raw");
    assert_eq!(raw.get("vote").and_then(Json::as_str), Some("unavailable"));
    assert!(
        raw.get("reason")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains(expected_raw)
    );
    assert_eq!(
        raw.get("configured").and_then(Json::as_bool),
        Some(configured)
    );
    assert!(events_of(&records, "tool.executed").is_empty());
    assert_eq!(assert_rule_uses(h, rule_id), 0);
    let (status, decided) = h.decide(approval_id, "deny", "idem-thread-unavail-deny");
    assert_eq!(status, 200, "{decided}");
    h.wait_state(run_id, "completed");
    let records = h.store().records().expect("records");
    assert!(events_of(&records, "tool.executed").is_empty());
    assert_eq!(assert_rule_uses(h, rule_id), 0);
}

#[test]
fn an_unavailable_checker_fails_closed_for_thread_reply_sends() {
    let h = send_harness("intent-thread-down", "allow", "matches");
    h.set_fail(503);
    let rule_id = create_thread_rule(&h, "idem-thread-rule-down");
    let run_id = h.create_run("reply to Sam with thanks", "idem-thread-down-run");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    assert_unavailable_thread(
        &h,
        &run_id,
        &approval,
        &rule_id,
        "intent checker is unavailable",
        "checker call failed",
        true,
    );
    assert_eq!(h.checker_requests().len(), 1);
}

#[test]
fn an_unconfigured_checker_also_fails_closed_for_thread_reply_sends() {
    let h = send_harness("intent-thread-unconfigured", "allow", "matches");
    h.remove_checker_config();
    let rule_id = create_thread_rule(&h, "idem-thread-rule-unconf");
    let run_id = h.create_run("reply to Sam with thanks", "idem-thread-unconf-run");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    assert_unavailable_thread(
        &h,
        &run_id,
        &approval,
        &rule_id,
        "intent checker is unavailable",
        "intent_checker is not configured",
        false,
    );
    assert!(h.checker_requests().is_empty());
}
