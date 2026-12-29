use hutch_daemon::json::Json;

use crate::harness::{
    Harness, create_rule, create_run, decide, detail, edit_rule, execute, future, revoke_rule,
    rules, wait_for_approval, wait_for_state,
};

pub(crate) fn rule_body(
    class: &str,
    scope_kind: &str,
    scope_value: &str,
    expires_at: &str,
    max_uses: u32,
    exception: Option<&str>,
) -> String {
    let exception = exception.unwrap_or("null");
    format!(
        r#"{{"action_class":"{class}","scope_kind":"{scope_kind}","scope_value":"{scope_value}","expires_at":"{expires_at}","max_uses":{max_uses},"send_exception":{exception}}}"#
    )
}

pub(crate) fn send_exception(
    thread_id: &str,
    user_participated: bool,
    same_recipients: bool,
    attachment_count: u32,
    recipients: &[&str],
) -> String {
    let recipients = recipients
        .iter()
        .map(|value| format!("\"{value}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"thread_id":"{thread_id}","user_participated":{user_participated},"same_recipients":{same_recipients},"attachment_count":{attachment_count},"recipients":[{recipients}]}}"#
    )
}

pub(crate) fn refused_count(records: &[Json]) -> usize {
    records
        .iter()
        .filter(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("event"))
                .and_then(Json::as_str)
                == Some("refused")
        })
        .count()
}

pub(crate) fn rule_id(view: &Json) -> String {
    view.get("id")
        .and_then(Json::as_str)
        .expect("rule id")
        .to_string()
}

pub(crate) fn of_type<'a>(records: &'a [Json], kind: &str) -> Vec<&'a Json> {
    records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some(kind))
        .collect()
}

fn create_class_rule(harness: &Harness) -> String {
    let run_id = create_run(harness.port, "echo hi", "idem-rule-run-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let body = rule_body("", "action_class", "execute", &future(3_600), 2, None);
    let (status, decided) = decide(
        harness.port,
        &approval_id,
        "idem-rule-decision-1",
        "approve_class",
        Some(&body),
    );
    assert_eq!(status, 200, "{decided}");
    wait_for_state(harness.port, &run_id, "completed");
    let listed = rules(harness.port);
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0].get("state").and_then(Json::as_str),
        Some("active")
    );
    assert_eq!(listed[0].get("uses_used").and_then(Json::as_u32), Some(0));
    let id = rule_id(&listed[0]);
    assert_eq!(
        decided.get("standing_rule_id").and_then(Json::as_str),
        Some(id.as_str())
    );
    id
}

#[test]
fn approve_class_creates_a_rule_that_allows_and_counts() {
    let (raw, summary) = execute("shell", "echo hi");
    let harness = Harness::new("s1-6-rule-life", "shell", &raw, &summary, 60);
    let id = create_class_rule(&harness);
    let run_two = create_run(harness.port, "echo hi again", "idem-rule-run-2");
    wait_for_state(harness.port, &run_two, "completed");
    let store = harness.open_store();
    let records = store.records().expect("records");
    let run_two_records = records
        .iter()
        .filter(|record| record.get("run_id").and_then(Json::as_str) == Some(run_two.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    let decisions = of_type(&run_two_records, "policy.decision");
    assert_eq!(decisions.len(), 1);
    let policy = decisions[0]
        .get("payload")
        .and_then(|payload| payload.get("decision"))
        .expect("decision");
    assert_eq!(policy.get("decision").and_then(Json::as_str), Some("allow"));
    assert_eq!(
        policy.get("reason_code").and_then(Json::as_str),
        Some("allowed_by_standing_rule")
    );
    assert_eq!(
        policy
            .get("matched_rule")
            .and_then(|rule| rule.get("id"))
            .and_then(Json::as_str),
        Some(id.as_str())
    );
    assert!(of_type(&run_two_records, "approval.requested").is_empty());
    assert_eq!(of_type(&run_two_records, "tool.executed").len(), 1);
    let listed = rules(harness.port);
    assert_eq!(listed[0].get("uses_used").and_then(Json::as_u32), Some(1));
}

#[test]
fn rule_state_survives_restart_and_revoke_parks() {
    let (raw, summary) = execute("shell", "echo hi");
    let mut harness = Harness::new("s1-6-rule-restart", "shell", &raw, &summary, 60);
    let id = create_class_rule(&harness);
    let run_two = create_run(harness.port, "echo before restart", "idem-rule-run-2");
    wait_for_state(harness.port, &run_two, "completed");
    harness.restart();
    let listed = rules(harness.port);
    assert_eq!(listed[0].get("uses_used").and_then(Json::as_u32), Some(1));
    assert_eq!(
        listed[0].get("state").and_then(Json::as_str),
        Some("active")
    );
    let (status, revoked) = revoke_rule(harness.port, &id, "idem-rule-revoke-1");
    assert_eq!(status, 200, "{revoked}");
    assert_eq!(revoked.get("state").and_then(Json::as_str), Some("revoked"));

    let run_three = create_run(harness.port, "echo after revoke", "idem-rule-run-3");
    wait_for_state(harness.port, &run_three, "waiting_approval");
    let pending = wait_for_approval(harness.port);
    let pending_id = pending
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let value = detail(harness.port, &run_three);
    let events = value
        .get("events")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    assert!(of_type(&events, "tool.executed").is_empty());
    let (status, _) = decide(
        harness.port,
        &pending_id,
        "idem-rule-decision-2",
        "deny",
        None,
    );
    assert_eq!(status, 200);
    wait_for_state(harness.port, &run_three, "completed");
}

#[test]
fn editing_a_rule_expiry_takes_effect_on_the_next_evaluation() {
    let (raw, summary) = execute("shell", "echo hi");
    let harness = Harness::new("s1-6-rule-edit", "shell", &raw, &summary, 60);
    let body = rule_body(
        "execute",
        "action_class",
        "execute",
        &future(3_600),
        5,
        None,
    );
    let (status, view) = create_rule(harness.port, "idem-rule-create-1", &body);
    assert_eq!(status, 201, "{view}");
    let id = rule_id(&view);

    let run_one = create_run(harness.port, "echo hi", "idem-edit-run-1");
    wait_for_state(harness.port, &run_one, "completed");
    assert_eq!(
        rules(harness.port)[0]
            .get("uses_used")
            .and_then(Json::as_u32),
        Some(1)
    );
    let (status, edited) = edit_rule(
        harness.port,
        &id,
        "idem-rule-edit-1",
        r#"{"expires_at":"2020-01-01T00:00:00Z"}"#,
    );
    assert_eq!(status, 200, "{edited}");
    assert_eq!(edited.get("state").and_then(Json::as_str), Some("expired"));

    let run_two = create_run(harness.port, "echo after expiry", "idem-edit-run-2");
    wait_for_state(harness.port, &run_two, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let (status, _) = decide(
        harness.port,
        &approval_id,
        "idem-edit-decision-1",
        "deny",
        None,
    );
    assert_eq!(status, 200);
    wait_for_state(harness.port, &run_two, "completed");
}

#[test]
fn one_time_decision_with_a_standing_rule_is_refused_and_stays_pending() {
    let (raw, summary) = execute("shell", "echo hi");
    let harness = Harness::new("s1-6-once-rule", "shell", &raw, &summary, 60);
    let run_id = create_run(harness.port, "echo hi", "idem-once-rule-run-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let body = rule_body("", "action_class", "execute", &future(3_600), 5, None);
    let (status, problem) = decide(
        harness.port,
        &approval_id,
        "idem-once-rule-decision-1",
        "approve_once",
        Some(&body),
    );
    assert_eq!(status, 400, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("invalid_standing_rule")
    );
    let current = crate::harness::get(harness.port, &format!("/v1/approvals/{approval_id}"));
    assert_eq!(
        current.get("state").and_then(Json::as_str),
        Some("pending"),
        "one-time refusal decided the approval anyway"
    );
    assert!(rules(harness.port).is_empty(), "a standing rule was stored");
    let (status, _) = decide(
        harness.port,
        &approval_id,
        "idem-once-rule-decision-2",
        "approve_once",
        None,
    );
    assert_eq!(status, 200);
    wait_for_state(harness.port, &run_id, "completed");
}

#[test]
fn approve_class_with_explicit_path_scope_creates_a_path_rule() {
    let raw = Json::object(vec![
        ("tool", Json::string("write_file")),
        ("path", Json::string("notes.txt")),
    ]);
    let harness = Harness::new("s1-6-path-scope", "write_file", &raw, "path: notes.txt", 60);
    let run_id = create_run(harness.port, "write notes", "idem-path-scope-run-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let body = rule_body(
        "write",
        "path",
        "notes.txt",
        &future(7 * 24 * 3_600),
        100,
        None,
    );
    let (status, decided) = decide(
        harness.port,
        &approval_id,
        "idem-path-scope-decision-1",
        "approve_class",
        Some(&body),
    );
    assert_eq!(status, 200, "{decided}");
    let listed = rules(harness.port);
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0]
            .get("scope")
            .and_then(|scope| scope.get("kind"))
            .and_then(Json::as_str),
        Some("path")
    );
    assert_eq!(
        listed[0]
            .get("scope")
            .and_then(|scope| scope.get("value"))
            .and_then(Json::as_str),
        Some("notes.txt")
    );
    wait_for_state(harness.port, &run_id, "completed");
}
