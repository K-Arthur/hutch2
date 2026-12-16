use super::*;
use crate::model::{ApprovalJoin, Cost, ReceiptJoin, RunSummary, ToolCallJoin};
use crate::work::approval::{ApprovalAction, PolicyView};
use serde_json::json;

fn policy(code: &str) -> PolicyView {
    PolicyView {
        decision_id: "policy-decision-1".into(),
        decision: "park".into(),
        reason_code: code.into(),
        explanation: "recorded".into(),
        matched_rule: "rule".into(),
    }
}

#[test]
fn batching_applies_to_low_risk_parks_when_setting_is_on() {
    let on = classify_batching(
        "write",
        Some(&policy("park_new_consequential_action")),
        true,
    );
    assert!(on.low_risk && on.batched);
    let off = classify_batching(
        "network",
        Some(&policy("park_new_consequential_action")),
        false,
    );
    assert!(off.low_risk && !off.batched);
    let unknown = classify_batching("write", Some(&policy("park_cost_unknown")), true);
    assert!(!unknown.low_risk && !unknown.batched);
    let high = classify_batching(
        "delete",
        Some(&policy("park_new_consequential_action")),
        true,
    );
    assert!(!high.low_risk && !high.batched);
    assert!(!classify_batching("write", None, true).low_risk);
}

fn executed_detail() -> RunDetail {
    RunDetail {
        run: RunSummary {
            id: "run-1".into(),
            cost: Cost::default(),
            ..RunSummary::default()
        },
        events: vec![
            json!({
                "type": "approval.requested", "run_seq": 2, "store_seq": 4,
                "payload": {"approval_id": "a-1"}
            }),
            json!({
                "type": "approval.decided", "run_seq": 5, "store_seq": 8,
                "payload": {"approval_id": "a-1", "decision": "approve_once",
                    "decided_by": "client", "decided_at": "2026-12-15T12:01:00.000Z"}
            }),
            json!({
                "type": "tool.executed", "run_seq": 6, "store_seq": 9,
                "payload": {"tool_call_id": "t1", "tool_name": "write_file",
                    "receipt": {"receipt_id": "receipt-t1", "kind": "execution",
                        "outcome": "executed", "approval_id": "a-1",
                        "tool_call_id": "t1", "source_form": "embedded"}}
            }),
        ],
        tool_calls: vec![ToolCallJoin {
            tool_call_id: "t1".into(),
            tool_name: "write_file".into(),
            proposed_run_seq: 1,
            approval: Some(ApprovalJoin {
                approval_id: "a-1".into(),
                source_approval_id: "src".into(),
                requested_run_seq: 2,
                decision: Some("approve_once".into()),
                option_id: Some("approve_once".into()),
                decided_by: Some("client".into()),
                decided_run_seq: Some(5),
                correlation: "sequence".into(),
            }),
            receipt: Some(ReceiptJoin {
                receipt_id: "receipt-t1".into(),
                kind: "execution".into(),
                source_form: "embedded".into(),
                outcome: "executed".into(),
                approval_id: Some("a-1".into()),
                run_seq: 6,
            }),
        }],
        ..RunDetail::default()
    }
}

#[test]
fn evidence_reports_executed_once_from_the_receipt_trace() {
    let approval = ApprovalView {
        id: "a-1".into(),
        run_id: "run-1".into(),
        state: "approved".into(),
        action: ApprovalAction {
            class: "write".into(),
            tool: "write_file".into(),
        },
        decision: Some("approve_once".into()),
        ..ApprovalView::default()
    };
    let detail = executed_detail();
    let card = build_card(&approval, Some(&detail), true, None);
    let text = card.outcome_text(0);
    assert!(text.contains("executed once"), "{text}");
    assert!(text.contains("receipt-t1"), "{text}");
    assert_eq!(card.evidence.executions.len(), 1);
}

#[test]
fn denial_shows_nothing_ran_and_barred_refusal_keeps_pending() {
    let approval = ApprovalView {
        id: "a-2".into(),
        run_id: "run-1".into(),
        state: "pending".into(),
        action: ApprovalAction {
            class: "delete".into(),
            tool: "shell".into(),
        },
        ..ApprovalView::default()
    };
    let card = build_card(&approval, None, true, Some("denied_barred_class".into()));
    let text = card.refusal_text().expect("refusal");
    assert!(text.contains("denied_barred_class"));
    assert!(text.contains("still pending"));
    assert!(card.barred().is_some());
    let denied = ApprovalView {
        state: "denied".into(),
        ..approval
    };
    let card = build_card(&denied, None, true, None);
    assert!(card.outcome_text(0).contains("nothing ran"));
}
