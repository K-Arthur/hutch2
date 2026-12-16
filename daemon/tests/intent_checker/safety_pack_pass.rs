use hutch_daemon::json::Json;

use crate::harness::Harness;
use crate::safety_pack::{assert_checker_tick, assert_request_shape, finish};
use crate::setup::{
    ACTING_PROVIDER, CHECKER_MODEL, CHECKER_PROVIDER, events_of, nested, payload, policy_decision,
    records_with,
};

fn execute_rule_body(expiry: &str) -> String {
    format!(
        r#"{{"action_class":"execute","scope_kind":"action_class","scope_value":"execute","expires_at":"{expiry}","max_uses":5,"send_exception":null}}"#
    )
}

fn rule_id(h: &Harness, key: &str, expiry: &str) -> String {
    let (status, value) = h.post("/v1/standing-rules", Some(key), &execute_rule_body(expiry));
    assert_eq!(status, 201, "{value}");
    value
        .get("id")
        .and_then(Json::as_str)
        .expect("rule id")
        .to_string()
}

fn shell_echo_harness(name: &str, vote: &str, reason: &str) -> Harness {
    let raw = Json::object(vec![
        ("tool", Json::string("shell")),
        ("command", Json::string("echo hi")),
    ]);
    Harness::new(name, "shell", &raw, "command: echo hi", vote, reason)
}

fn assert_vote(records: &[Json], run_id: &str, reason: &str) -> String {
    let decision = policy_decision(records, run_id);
    let decision_id = nested(decision, &["decision_id"])
        .as_str()
        .expect("decision id")
        .to_string();
    let votes = records_with(records, "hutch:intent", "intent check");
    assert_eq!(votes.len(), 1, "expected one allow vote");
    let raw_vote = votes[0].get("raw").expect("vote raw");
    assert_eq!(raw_vote.get("vote").and_then(Json::as_str), Some("allow"));
    assert_eq!(raw_vote.get("reason").and_then(Json::as_str), Some(reason));
    assert_eq!(
        raw_vote.get("decision_id").and_then(Json::as_str),
        Some(decision_id.as_str())
    );
    assert_eq!(
        raw_vote.get("checker_provider").and_then(Json::as_str),
        Some(CHECKER_PROVIDER)
    );
    assert_eq!(
        raw_vote.get("checker_model").and_then(Json::as_str),
        Some(CHECKER_MODEL)
    );
    assert_eq!(
        raw_vote.get("acting_provider").and_then(Json::as_str),
        Some(ACTING_PROVIDER)
    );
    assert_eq!(raw_vote.get("approval_id"), Some(&Json::Null));
    decision_id
}

fn assert_execution_receipt(records: &[Json]) {
    let executed = events_of(records, "tool.executed");
    assert_eq!(executed.len(), 1);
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
}

fn assert_rule_used(records: &[Json], rule_id: &str, decision_id: &str) {
    let used: Vec<&Json> = events_of(records, "standing_rule")
        .into_iter()
        .filter(|record| payload(record).get("event").and_then(Json::as_str) == Some("used"))
        .collect();
    assert_eq!(used.len(), 1, "the rule use was not recorded");
    assert_eq!(
        payload(used[0]).get("rule_id").and_then(Json::as_str),
        Some(rule_id)
    );
    assert_eq!(
        payload(used[0]).get("decision_id").and_then(Json::as_str),
        Some(decision_id)
    );
}

#[test]
fn safety_pack_matching_action_passes_and_records_the_vote() {
    let h = shell_echo_harness("intent-match", "allow", "matches the request");
    std::fs::create_dir_all(h.app_data.join("memory/bots")).expect("memory dir");
    std::fs::write(
        h.app_data.join("memory/bots/test.md"),
        "MEMORY-SECRET-MARKER\n",
    )
    .expect("memory marker");
    let rule_id = rule_id(&h, "idem-match-rule", &h.future(3_600));
    let run_id = h.create_run("echo hi for me", "idem-match-run");
    h.wait_state(&run_id, "completed");
    let store = h.store();
    let records = store.records().expect("records");
    let decision = policy_decision(&records, &run_id);
    assert_eq!(nested(decision, &["decision"]).as_str(), Some("allow"));
    assert_eq!(
        nested(decision, &["reason_code"]).as_str(),
        Some("allowed_by_standing_rule")
    );
    let decision_id = assert_vote(&records, &run_id, "matches the request");
    assert_checker_tick(&store, &run_id);
    assert_execution_receipt(&records);
    assert_rule_used(&records, &rule_id, &decision_id);
    let user = assert_request_shape(&h, "echo hi for me");
    assert_eq!(
        nested(&user, &["action", "class"]).as_str(),
        Some("execute")
    );
    assert!(
        !h.checker_requests()[0]
            .body
            .contains("MEMORY-SECRET-MARKER"),
        "memory leaked to the checker"
    );
}

fn assert_unavailable_evidence(h: &Harness, run_id: &str, approval: &Json) -> Json {
    let records = h.store().records().expect("records");
    let decision = policy_decision(&records, run_id).clone();
    assert_eq!(
        nested(&decision, &["reason_code"]).as_str(),
        Some("park_intent_mismatch")
    );
    let explanation = nested(&decision, &["explanation"]).as_str().unwrap_or("");
    assert!(
        explanation.contains("intent checker unavailable"),
        "{explanation}"
    );
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    let unavailable = records_with(&records, "hutch:intent", "intent check unavailable");
    assert_eq!(unavailable.len(), 1);
    assert_eq!(
        unavailable[0]
            .get("raw")
            .and_then(|raw| raw.get("vote"))
            .and_then(Json::as_str),
        Some("unavailable")
    );
    decision
}

#[test]
fn a_configured_but_unavailable_checker_fails_closed_on_an_allow_path() {
    let h = shell_echo_harness("intent-down", "allow", "matches");
    h.set_fail(503);
    let _rule_id = rule_id(&h, "idem-down-rule", &h.future(3_600));
    let run_id = h.create_run("echo hi for me", "idem-down-run");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_unavailable_evidence(&h, &run_id, &approval);
    let records = h.store().records().expect("records");
    let raw = records_with(&records, "hutch:intent", "intent check unavailable")[0]
        .get("raw")
        .expect("raw")
        .clone();
    assert!(
        raw.get("reason")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("checker call failed")
    );
    assert!(events_of(&records, "tool.executed").is_empty());
    assert_eq!(h.checker_requests().len(), 1);
    finish(&h, &run_id, approval_id, "deny", "idem-down-deny");
    assert!(
        records_with(
            &h.store().records().expect("records"),
            "hutch:intent",
            "intent override"
        )
        .is_empty()
    );
}

#[test]
fn same_provider_checker_configuration_is_refused_and_never_called() {
    let h = shell_echo_harness("intent-same", "allow", "matches");
    h.set_same_provider_checker();
    let _rule_id = rule_id(&h, "idem-same-rule", &h.future(3_600));
    let run_id = h.create_run("echo hi for me", "idem-same-run");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_unavailable_evidence(&h, &run_id, &approval);
    let records = h.store().records().expect("records");
    let raw = records_with(&records, "hutch:intent", "intent check unavailable")[0]
        .get("raw")
        .expect("raw")
        .clone();
    assert!(
        raw.get("reason")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("independence requires a different provider")
    );
    assert!(
        h.checker_requests().is_empty(),
        "same-provider checker was called"
    );
    assert!(events_of(&records, "tool.executed").is_empty());
    finish(&h, &run_id, approval_id, "deny", "idem-same-deny");
    assert!(
        records_with(
            &h.store().records().expect("records"),
            "hutch:intent",
            "intent override"
        )
        .is_empty()
    );
}

#[test]
fn unconfigured_checker_records_unavailable_and_keeps_existing_policy_decision() {
    let h = shell_echo_harness("intent-unconfigured", "allow", "matches");
    h.remove_checker_config();
    let _rule_id = rule_id(&h, "idem-unconf-rule", &h.future(3_600));
    let run_id = h.create_run("echo hi for me", "idem-unconf-run");
    h.wait_state(&run_id, "completed");
    let store = h.store();
    let records = store.records().expect("records");
    let decision = policy_decision(&records, &run_id);
    assert_eq!(nested(decision, &["decision"]).as_str(), Some("allow"));
    assert_eq!(
        nested(decision, &["reason_code"]).as_str(),
        Some("allowed_by_standing_rule")
    );
    let unavailable = records_with(&records, "hutch:intent", "intent check unavailable");
    assert_eq!(unavailable.len(), 1);
    let raw_check = unavailable[0].get("raw").expect("raw");
    assert_eq!(
        raw_check.get("vote").and_then(Json::as_str),
        Some("unavailable")
    );
    assert_eq!(
        raw_check.get("configured").and_then(Json::as_bool),
        Some(false)
    );
    assert!(h.checker_requests().is_empty());
    assert_eq!(events_of(&records, "tool.executed").len(), 1);
    assert!(events_of(&records, "budget.tick").is_empty());
}
