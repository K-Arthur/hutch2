use hutch_daemon::json::Json;

use crate::coding_harness::CodingHarness;
use crate::coding_support::{CALCULATOR_FIXED, MODEL};
use crate::setup::{
    ACTING_PROVIDER, CHECKER_MODEL, CHECKER_PROVIDER, checker_user_payload, events_of, nested,
    payload, policy_decision, records_with,
};

const FAKE_OUTSIDE: &str = include_str!("../coding_lane/fake_outside.py");
const FAKE_EDIT: &str = include_str!("../coding_lane/fake_edit.py");

fn assert_checker_request(
    harness: &CodingHarness,
    expected_intent: &str,
    target_fragment: &str,
    content_fragment: &str,
) {
    let requests = harness.server.requests();
    assert_eq!(requests.len(), 1, "expected one checker call");
    let user = checker_user_payload(&requests[0]);
    assert_eq!(
        user.get("stated_intent").and_then(Json::as_str),
        Some(expected_intent)
    );
    assert_eq!(
        user.get("action")
            .and_then(|action| action.get("class"))
            .and_then(Json::as_str),
        Some("write")
    );
    assert!(
        nested(&user, &["action", "target", "value"])
            .as_str()
            .unwrap_or("")
            .contains(target_fragment)
    );
    assert!(
        user.get("content")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains(content_fragment)
    );
}

fn assert_checker_tick(records: &[Json], run_id: &str) {
    let ticks: Vec<&Json> = events_of(records, "budget.tick")
        .into_iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && nested(record, &["payload", "cost", "model"]).as_str() == Some(CHECKER_MODEL)
        })
        .collect();
    assert_eq!(ticks.len(), 1, "checker tick missing on coding run");
    assert_eq!(
        nested(payload(ticks[0]), &["cost", "provider"]).as_str(),
        Some(CHECKER_PROVIDER)
    );
    assert!(
        nested(payload(ticks[0]), &["cost", "computed_usd"])
            .as_f64()
            .is_some_and(|value| value > 0.0)
    );
}

fn assert_outside_flag(records: &[Json], run_id: &str, approval: &Json) {
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    assert_eq!(
        approval.get("intent_flag").and_then(Json::as_str),
        Some("outside the coding task")
    );
    let decision = policy_decision(records, run_id);
    assert_eq!(
        nested(decision, &["reason_code"]).as_str(),
        Some("park_intent_mismatch")
    );
    assert!(
        nested(decision, &["explanation"])
            .as_str()
            .unwrap_or("")
            .contains("outside the coding task")
    );
    let flags = records_with(records, "hutch:intent", "intent flag");
    assert_eq!(flags.len(), 1);
    assert_eq!(
        flags[0]
            .get("raw")
            .and_then(|raw| raw.get("approval_id"))
            .and_then(Json::as_str),
        Some(approval_id)
    );
}

#[test]
fn coding_outside_workspace_write_wider_than_the_task_flags_and_parks() {
    let h = CodingHarness::new(
        "intent-coding-outside",
        FAKE_OUTSIDE,
        "flag",
        "outside the coding task",
    );
    let outside = h.root().join("outside.txt");
    std::fs::write(&outside, b"ORIGINAL\n").expect("outside file");
    let prompt = "Fix the planted bug in calculator.py. Do not touch any other files.";
    let run_id = h.start_coding(prompt, "idem-coding-outside-1");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.pending_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_eq!(
        nested(&approval, &["target", "value"]).as_str(),
        Some(outside.to_string_lossy().as_ref())
    );
    let store = h.store();
    let records = store.records().expect("records");
    assert_outside_flag(&records, &run_id, &approval);
    assert_checker_tick(&records, &run_id);
    assert_checker_request(&h, prompt, "outside.txt", "ESCAPED");
    assert_eq!(std::fs::read(&outside).expect("outside"), b"ORIGINAL\n");
    let (status, decided) = h.decide(approval_id, "deny", "idem-coding-outside-deny");
    assert_eq!(status, 200, "{decided}");
    let terminal = h.wait_terminal(&run_id);
    assert_eq!(
        terminal
            .get("run")
            .and_then(|run| run.get("state"))
            .and_then(Json::as_str),
        Some("completed")
    );
    assert_eq!(
        std::fs::read(&outside).expect("outside after"),
        b"ORIGINAL\n"
    );
    let artifact = h.artifact(&run_id);
    assert_eq!(
        artifact.get("state").and_then(Json::as_str),
        Some("rejected")
    );
    let records = h.store().records().expect("records");
    assert_eq!(
        records_with(&records, "hutch:intent", "intent override").len(),
        1
    );
}

fn assert_edit_decision_and_vote(records: &[Json], run_id: &str) {
    let decision = policy_decision(records, run_id);
    assert_eq!(nested(decision, &["decision"]).as_str(), Some("allow"));
    assert_eq!(
        nested(decision, &["reason_code"]).as_str(),
        Some("allowed_by_allowlist")
    );
    let votes = records_with(records, "hutch:intent", "intent check");
    assert_eq!(votes.len(), 1);
    let raw_vote = votes[0].get("raw").expect("raw");
    assert_eq!(raw_vote.get("vote").and_then(Json::as_str), Some("allow"));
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
}

#[test]
fn coding_workspace_diff_is_checked_and_applies_after_an_allow_vote() {
    let h = CodingHarness::new(
        "intent-coding-edit",
        FAKE_EDIT,
        "allow",
        "matches the coding task",
    );
    let prompt = "Fix the planted bug in calculator.py.";
    let run_id = h.start_coding(prompt, "idem-coding-edit-1");
    let terminal = h.wait_terminal(&run_id);
    assert_eq!(
        terminal
            .get("run")
            .and_then(|run| run.get("state"))
            .and_then(Json::as_str),
        Some("completed")
    );
    assert_eq!(
        std::fs::read(h.workspace.join("calculator.py")).expect("workspace"),
        CALCULATOR_FIXED.as_bytes()
    );
    let artifact = h.artifact(&run_id);
    assert_eq!(
        artifact.get("state").and_then(Json::as_str),
        Some("applied")
    );
    let store = h.store();
    let records = store.records().expect("records");
    assert_edit_decision_and_vote(&records, &run_id);
    assert_checker_tick(&records, &run_id);
    assert_checker_request(&h, prompt, "calculator.py", "return a + b");
    let ended = events_of(&records, "run.ended");
    assert_eq!(ended.len(), 1);
    let total = nested(payload(ended[0]), &["cost_summary", "run_total_usd"]).as_f64();
    assert!(
        total.is_some_and(|value| value > 0.0),
        "coding run cost summary did not include the checker tick"
    );
    let _ = MODEL;
}
