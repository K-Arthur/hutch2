use super::*;

pub fn barred_batch() -> (RunDetail, Vec<ApprovalView>) {
    let delete = approval(
        "a-delete",
        "run-12",
        "delete",
        "shell",
        "disposable.txt",
        &["approve_once", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-delete",
    );
    let write = approval(
        "a-batch-write",
        "run-12",
        "write",
        "write_file",
        "trip.md",
        &["approve_once", "approve_class", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-batch-write",
    );
    let read = approval(
        "a-batch-read",
        "run-12",
        "read",
        "file.read",
        "trip.md",
        &["approve_once", "approve_class", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-batch-read",
    );
    let events = vec![
        policy_event(1, 1, &delete.id, &delete.decision_id.clone().unwrap()),
        approval_event(2, 2, &delete),
        policy_event(3, 3, &write.id, &write.decision_id.clone().unwrap()),
        approval_event(4, 4, &write),
        policy_event(5, 5, &read.id, &read.decision_id.clone().unwrap()),
        approval_event(6, 6, &read),
    ];
    let run = detail(
        run_summary("run-12", "waiting_approval", false, "Clean up"),
        events,
    );
    (run, vec![delete, write, read])
}

pub fn activity_fixture() -> (RunDetail, ApprovalView, StandingRule) {
    let approval = approval(
        "a-write",
        "run-12",
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "approve_class", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-write",
    );
    let approved = ApprovalView {
        state: "approved".into(),
        decision: Some("approve_class".into()),
        decided_at: Some("2026-12-15T12:01:00.000Z".into()),
        standing_rule_id: Some("rule-1".into()),
        ..approval.clone()
    };
    let mut revoked_rule = rule("rule-1", "write", "~/notes", 59);
    revoked_rule.state = "revoked".into();
    revoked_rule.revoked_at = Some("2026-12-15T12:02:00.000Z".into());
    let mut run = detail(
        run_summary("run-12", "completed", true, "Tidy notes"),
        vec![
            approval_event(1, 1, &approval),
            json!({
                "type": "approval.decided", "run_seq": 2, "store_seq": 2,
                "occurred_at": "2026-12-15T12:01:00.000Z",
                "payload": {"approval_id": "a-write", "decision": "approve_class",
                    "decided_by": "client", "decided_at": "2026-12-15T12:01:00.000Z",
                    "standing_rule_id": "rule-1"}
            }),
            json!({
                "type": "standing_rule", "run_seq": 3, "store_seq": 3,
                "occurred_at": "2026-12-15T12:02:00.000Z",
                "payload": {"event": "revoked", "rule_id": "rule-1", "actor": "client"}
            }),
        ],
    );
    run.run.event_cursor = 3;
    (run, approved, revoked_rule)
}

pub fn batch_input_fixture() -> (RunDetail, Vec<ApprovalView>) {
    let first = approval(
        "a-1",
        "run-12",
        "write",
        "write_file",
        "one.txt",
        &["approve_once", "approve_class", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-1",
    );
    let second = approval(
        "a-2",
        "run-12",
        "read",
        "file.read",
        "two.txt",
        &["approve_once", "approve_class", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-2",
    );
    let expired = approval(
        "a-3",
        "run-12",
        "network",
        "http_request",
        "example.com",
        &["approve_once", "deny"],
        "2020-01-01T00:00:00.000Z",
        "pd-3",
    );
    let events = vec![
        policy_event(1, 1, "a-1", "pd-1"),
        approval_event(2, 2, &first),
        policy_event(3, 3, "a-2", "pd-2"),
        approval_event(4, 4, &second),
        policy_event(5, 5, "a-3", "pd-3"),
        approval_event(6, 6, &expired),
    ];
    let run = detail(
        run_summary("run-12", "waiting_approval", false, "Batch"),
        events,
    );
    (run, vec![first, second, expired])
}
