use hutch_daemon::json::Json;

use crate::harness::{
    Harness, call, create_run, decide, detail, execute, get, send, wait_for_approval,
    wait_for_approval_state, wait_for_state,
};

fn of_type<'a>(records: &'a [Json], kind: &str) -> Vec<&'a Json> {
    records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some(kind))
        .collect()
}

fn payload(record: &Json) -> &Json {
    record.get("payload").expect("payload")
}

fn no_unmapped_policy(records: &[Json]) {
    assert!(
        !records.iter().any(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some("hutch:policy")
        }),
        "a policy decision or state change was written as an unmapped record"
    );
}

fn assert_channel_policy_fields(port: u16, approval: &Json, approval_id: &str) -> (String, String) {
    let reason = approval
        .get("policy_reason")
        .and_then(Json::as_str)
        .expect("policy_reason in channel JSON")
        .to_string();
    let decision_id = approval
        .get("decision_id")
        .and_then(Json::as_str)
        .expect("decision_id in channel JSON")
        .to_string();
    assert_eq!(reason, "park_new_consequential_action");
    let fetched = get(port, &format!("/v1/approvals/{approval_id}"));
    assert_eq!(
        fetched.get("policy_reason").and_then(Json::as_str),
        Some(reason.as_str())
    );
    assert_eq!(
        fetched.get("decision_id").and_then(Json::as_str),
        Some(decision_id.as_str())
    );
    (reason, decision_id)
}

fn assert_policy_decision_matches(records: &[Json], decision_id: &str, reason: &str) {
    let decisions = of_type(records, "policy.decision");
    let embedded = payload(decisions[0]).get("decision").expect("decision");
    assert_eq!(
        embedded.get("decision_id").and_then(Json::as_str),
        Some(decision_id)
    );
    assert_eq!(
        embedded.get("reason_code").and_then(Json::as_str),
        Some(reason)
    );
}

fn approve_evidence(records: &[Json], approval_id: &str) {
    let executed = of_type(records, "tool.executed");
    assert_eq!(executed.len(), 1, "the action must execute exactly once");
    let receipt = payload(executed[0]).get("receipt").expect("receipt");
    assert_eq!(
        receipt.get("kind").and_then(Json::as_str),
        Some("execution")
    );
    assert_eq!(
        receipt.get("source_form").and_then(Json::as_str),
        Some("embedded")
    );
    assert_eq!(
        receipt.get("approval_id").and_then(Json::as_str),
        Some(approval_id)
    );
    assert_eq!(of_type(records, "tool.proposed").len(), 1);
    let requests = of_type(records, "approval.requested");
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].get("schema_version").and_then(Json::as_str),
        Some(hutch_daemon::store::SCHEMA_VERSION)
    );
    let request = payload(requests[0]);
    assert_eq!(
        request.get("policy_reason").and_then(Json::as_str),
        Some("park_new_consequential_action")
    );
    let decision_id = request
        .get("decision_id")
        .and_then(Json::as_str)
        .expect("decision id");
    assert!(request.get("requested_at").and_then(Json::as_str).is_some());
    let decisions = of_type(records, "policy.decision");
    assert_eq!(decisions.len(), 1);
    let policy = payload(decisions[0]).get("decision").expect("decision");
    assert_eq!(policy.get("decision").and_then(Json::as_str), Some("park"));
    assert_eq!(
        policy.get("decision_id").and_then(Json::as_str),
        Some(decision_id)
    );
    assert_eq!(
        payload(decisions[0])
            .get("approval_id")
            .and_then(Json::as_str),
        Some(approval_id)
    );
    let decided = of_type(records, "approval.decided");
    assert_eq!(decided.len(), 1);
    assert_eq!(
        payload(decided[0]).get("decision").and_then(Json::as_str),
        Some("approve_once")
    );
    assert_eq!(of_type(records, "run.ended").len(), 1);
    no_unmapped_policy(records);
}

#[test]
fn approve_once_completes_the_full_loop() {
    let (raw, summary) = execute("shell", "rm -f disposable.txt");
    let harness = Harness::new("s1-6-approve", "shell", &raw, &summary, 60);
    let run_id = create_run(harness.port, "delete the disposable file", "idem-approve-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let (reason, decision_id) = assert_channel_policy_fields(harness.port, &approval, &approval_id);
    assert_eq!(
        approval
            .get("action")
            .and_then(|action| action.get("class"))
            .and_then(Json::as_str),
        Some("delete")
    );
    let (status, decided) = decide(
        harness.port,
        &approval_id,
        "idem-decision-1",
        "approve_once",
        None,
    );
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        decided.get("state").and_then(Json::as_str),
        Some("approved")
    );
    wait_for_state(harness.port, &run_id, "completed");

    let store = harness.open_store();
    let records = store.records().expect("records");
    approve_evidence(&records, &approval_id);
    assert_policy_decision_matches(&records, &decision_id, &reason);

    let joined = detail(harness.port, &run_id);
    let calls = joined
        .get("tool_calls")
        .and_then(Json::as_array)
        .expect("tool calls");
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0]
            .get("approval")
            .is_some_and(|value| !matches!(value, Json::Null))
    );
    assert!(
        calls[0]
            .get("receipt")
            .is_some_and(|value| !matches!(value, Json::Null))
    );
}

#[test]
fn deny_records_a_standalone_receipt_and_never_executes() {
    let (raw, summary) = send("http://127.0.0.1:8080/send");
    let harness = Harness::new("s1-6-deny", "http_request", &raw, &summary, 60);
    let run_id = create_run(harness.port, "send the message", "idem-deny-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let (status, decided) = decide(harness.port, &approval_id, "idem-decision-2", "deny", None);
    assert_eq!(status, 200, "{decided}");
    assert_eq!(decided.get("state").and_then(Json::as_str), Some("denied"));
    wait_for_state(harness.port, &run_id, "completed");

    let store = harness.open_store();
    let records = store.records().expect("records");
    assert!(
        of_type(&records, "tool.executed").is_empty(),
        "a denied action executed"
    );
    let receipts = of_type(&records, "receipt.stored");
    assert_eq!(receipts.len(), 1, "the denial receipt is not standalone");
    let receipt = payload(receipts[0]).get("receipt").expect("receipt");
    assert_eq!(receipt.get("kind").and_then(Json::as_str), Some("denial"));
    assert_eq!(
        receipt.get("source_form").and_then(Json::as_str),
        Some("standalone")
    );
    assert_eq!(
        receipt.get("approval_id").and_then(Json::as_str),
        Some(approval_id.as_str())
    );
    assert_eq!(
        receipt.get("outcome").and_then(Json::as_str),
        Some("denied")
    );
    let decided = of_type(&records, "approval.decided");
    assert_eq!(
        payload(decided[0]).get("decision").and_then(Json::as_str),
        Some("deny")
    );
    assert_eq!(of_type(&records, "run.ended").len(), 1);
    no_unmapped_policy(&records);
}

#[test]
fn expiry_denies_the_held_request_and_refuses_a_late_decision() {
    let (raw, summary) = execute("shell", "rm -f disposable.txt");
    let harness = Harness::new("s1-6-expiry", "shell", &raw, &summary, 30);
    let run_id = create_run(harness.port, "delete the disposable file", "idem-expiry-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    wait_for_approval_state(harness.port, &approval_id, "expired");
    let (status, late) = decide(
        harness.port,
        &approval_id,
        "idem-decision-3",
        "approve_once",
        None,
    );
    assert_eq!(status, 409, "a late decision was accepted: {late}");
    assert_eq!(
        late.get("code").and_then(Json::as_str),
        Some("approval_decision_failed")
    );
    wait_for_state(harness.port, &run_id, "completed");

    let store = harness.open_store();
    let records = store.records().expect("records");
    let expired = of_type(&records, "approval.expired");
    assert_eq!(expired.len(), 1);
    let request = of_type(&records, "approval.requested");
    assert!(
        payload(request[0])
            .get("requested_at")
            .and_then(Json::as_str)
            .is_some()
    );
    assert!(
        payload(expired[0])
            .get("reason")
            .and_then(Json::as_str)
            .is_some_and(|reason| reason.contains("timeout")),
        "the expiry was not the bounded timeout"
    );
    assert!(of_type(&records, "tool.executed").is_empty());
    assert_eq!(of_type(&records, "receipt.stored").len(), 1);
    no_unmapped_policy(&records);
}

#[test]
fn a_run_end_withdraws_a_parked_approval() {
    let (raw, summary) = execute("shell", "rm -f disposable.txt");
    let harness = Harness::new("s1-6-withdraw", "shell", &raw, &summary, 60);
    let run_id = create_run(
        harness.port,
        "delete the disposable file",
        "idem-withdraw-1",
    );
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let (status, _) = call(
        harness.port,
        "POST",
        &format!("/v1/runs/{run_id}/cancel"),
        None,
        "",
    );
    assert_eq!(status, 202);
    wait_for_approval_state(harness.port, &approval_id, "withdrawn");
    wait_for_state(harness.port, &run_id, "cancelled");
    let (status, late) = decide(harness.port, &approval_id, "idem-decision-4", "deny", None);
    assert_eq!(
        status, 409,
        "a withdrawn approval accepted a decision: {late}"
    );

    let store = harness.open_store();
    let records = store.records().expect("records");
    assert_eq!(of_type(&records, "approval.withdrawn").len(), 1);
    assert!(of_type(&records, "tool.executed").is_empty());
    no_unmapped_policy(&records);
}

#[test]
fn a_daemon_stop_withdraws_a_parked_approval() {
    let (raw, summary) = execute("shell", "rm -f disposable.txt");
    let harness = Harness::new("s1-6-stop", "shell", &raw, &summary, 60);
    let run_id = create_run(harness.port, "delete the disposable file", "idem-stop-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let (status, _) = call(harness.port, "POST", "/v1/daemon/stop", None, "");
    assert_eq!(status, 200);
    wait_for_approval_state(harness.port, &approval_id, "withdrawn");

    let store = harness.open_store();
    let records = store.records().expect("records");
    assert_eq!(of_type(&records, "approval.withdrawn").len(), 1);
    assert!(of_type(&records, "tool.executed").is_empty());
    no_unmapped_policy(&records);
}
