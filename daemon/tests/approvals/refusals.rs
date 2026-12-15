use hutch_daemon::json::Json;

use crate::harness::{
    Harness, create_rule, create_run, decide, execute, future, get, revoke_rule, rules, send,
    wait_for_approval, wait_for_state,
};
use crate::rules::{refused_count, rule_body, rule_id, send_exception};

#[test]
fn barred_classes_are_refused_at_creation() {
    let (raw, summary) = execute("shell", "echo hi");
    let harness = Harness::new("s1-6-barred", "shell", &raw, &summary, 60);
    for class in ["pay", "sign", "delete"] {
        let body = rule_body(class, "action_class", class, &future(3_600), 1, None);
        let (status, problem) = create_rule(harness.port, &format!("idem-barred-{class}"), &body);
        assert_eq!(status, 409, "{class} was not refused: {problem}");
        assert_eq!(
            problem.get("code").and_then(Json::as_str),
            Some("denied_barred_class"),
            "{class}"
        );
    }
    assert!(rules(harness.port).is_empty(), "a refused rule was stored");
    assert_eq!(refused_count(&harness.rule_events()), 3);
}

fn send_rule(exception: Option<&str>) -> String {
    rule_body(
        "send",
        "sender",
        "sam@example.com",
        &future(3_600),
        1,
        exception,
    )
}

#[test]
fn a_new_thread_or_changed_recipient_is_refused_at_creation() {
    let (raw, summary) = execute("shell", "echo hi");
    let harness = Harness::new("s1-6-send-scope", "shell", &raw, &summary, 60);
    let (status, problem) = create_rule(harness.port, "idem-send-new-thread", &send_rule(None));
    assert_eq!(status, 409, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("denied_send_not_reply")
    );
    let changed = send_exception("thread-1", true, false, 0, &["sam@example.com"]);
    let (status, problem) = create_rule(
        harness.port,
        "idem-send-new-recipient",
        &send_rule(Some(&changed)),
    );
    assert_eq!(status, 409, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("denied_send_not_reply")
    );
    assert!(rules(harness.port).is_empty(), "a refused rule was stored");
    assert_eq!(refused_count(&harness.rule_events()), 2);
}

#[test]
fn a_bulk_or_attachment_send_is_refused_at_creation() {
    let (raw, summary) = execute("shell", "echo hi");
    let harness = Harness::new("s1-6-send-bulk", "shell", &raw, &summary, 60);
    let bulk = send_exception(
        "thread-1",
        true,
        true,
        0,
        &["sam@example.com", "other@example.com"],
    );
    let (status, problem) = create_rule(harness.port, "idem-send-bulk", &send_rule(Some(&bulk)));
    assert_eq!(status, 409, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("denied_send_not_reply")
    );
    let attachment = send_exception("thread-1", true, true, 1, &["sam@example.com"]);
    let (status, problem) = create_rule(
        harness.port,
        "idem-send-attachment",
        &send_rule(Some(&attachment)),
    );
    assert_eq!(status, 409, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("denied_attachment_in_reply")
    );
    assert!(rules(harness.port).is_empty(), "a refused rule was stored");
    assert_eq!(refused_count(&harness.rule_events()), 2);
}

#[test]
fn approve_class_on_a_delete_is_refused_and_the_approval_stays_pending() {
    let (raw, summary) = execute("shell", "rm -f disposable.txt");
    let harness = Harness::new("s1-6-rule-delete", "shell", &raw, &summary, 60);
    let run_id = create_run(harness.port, "delete it", "idem-delete-run-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let body = rule_body("", "action_class", "delete", &future(3_600), 1, None);
    let (status, problem) = decide(
        harness.port,
        &approval_id,
        "idem-delete-approve-class",
        "approve_class",
        Some(&body),
    );
    assert_eq!(status, 409, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("denied_barred_class")
    );
    let current = get(harness.port, &format!("/v1/approvals/{approval_id}"));
    assert_eq!(
        current.get("state").and_then(Json::as_str),
        Some("pending"),
        "the refused rule decided the approval anyway"
    );
    assert!(rules(harness.port).is_empty());
    assert!(refused_count(&harness.rule_events()) >= 1);
    let (status, _) = decide(
        harness.port,
        &approval_id,
        "idem-delete-approve-once",
        "approve_once",
        None,
    );
    assert_eq!(status, 200);
    wait_for_state(harness.port, &run_id, "completed");
}

#[test]
fn a_thread_send_rule_is_listed_but_authorises_nothing_yet() {
    let (raw, summary) = send("http://127.0.0.1:8080/send");
    let harness = Harness::new("s1-6-thread-rule", "http_request", &raw, &summary, 60);
    let exception = send_exception("thread-1", true, true, 0, &["sam@example.com"]);
    let body = rule_body(
        "send",
        "sender",
        "sam@example.com",
        &future(3_600),
        3,
        Some(&exception),
    );
    let (status, view) = create_rule(harness.port, "idem-thread-rule-1", &body);
    assert_eq!(status, 201, "{view}");
    let id = rule_id(&view);
    assert_eq!(view.get("state").and_then(Json::as_str), Some("active"));
    assert!(
        view.get("send_exception")
            .is_some_and(|value| !matches!(value, Json::Null))
    );

    let run_id = create_run(harness.port, "reply in the thread", "idem-thread-run-1");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    assert_eq!(
        rules(harness.port)[0]
            .get("uses_used")
            .and_then(Json::as_u32),
        Some(0),
        "a dormant thread rule was counted as used"
    );
    let (status, _) = decide(
        harness.port,
        &approval_id,
        "idem-thread-decision-1",
        "deny",
        None,
    );
    assert_eq!(status, 200);
    wait_for_state(harness.port, &run_id, "completed");
    let (status, revoked) = revoke_rule(harness.port, &id, "idem-thread-revoke-1");
    assert_eq!(status, 200, "{revoked}");
    assert_eq!(revoked.get("state").and_then(Json::as_str), Some("revoked"));
}
