use super::*;
use serde_json::json;

#[test]
fn interrupted_and_cancelled_are_never_shown_as_done() {
    let detail = RunDetail {
        run: RunSummary {
            id: "run-1".into(),
            state: "interrupted".into(),
            terminal: true,
            stop_reason: Some("error".into()),
            ..RunSummary::default()
        },
        events: vec![
            json!({
                "type": "run.started", "run_seq": 1, "store_seq": 1,
                "payload": {"prompt": "p", "backend": "zeroclaw"}
            }),
            json!({
                "type": "tool.proposed", "run_seq": 2, "store_seq": 2,
                "payload": {"tool_call_id": "t1", "tool_name": "shell",
                    "raw_input": {"command": "ls"}}
            }),
            json!({
                "type": "run.ended", "run_seq": 3, "store_seq": 3,
                "payload": {"stop_reason": "error"}
            }),
        ],
        tool_calls: vec![crate::model::ToolCallJoin {
            tool_call_id: "t1".into(),
            tool_name: "shell".into(),
            proposed_run_seq: 2,
            approval: None,
            receipt: None,
        }],
        ..RunDetail::default()
    };
    let view = build_run_detail(&detail, 0);
    assert_eq!(view.state, "interrupted");
    assert!(view.state_summary().contains("interrupted"));
    assert_eq!(view.steps.len(), 1);
    assert_ne!(view.steps[0].state, "done");
    assert!(view.receipts.is_empty());
}

#[test]
fn receipts_in_detail_are_traced_to_events() {
    let detail = RunDetail {
        run: RunSummary {
            id: "run-1".into(),
            state: "completed".into(),
            terminal: true,
            ..RunSummary::default()
        },
        events: vec![json!({
            "type": "receipt.stored", "run_seq": 3, "store_seq": 7,
            "payload": {"receipt": {"receipt_id": "receipt-t1", "kind": "denial",
                "outcome": "denied", "source_form": "standalone",
                "tool_call_id": "t1", "approval_id": "a-1"}}
        })],
        tool_calls: vec![crate::model::ToolCallJoin {
            tool_call_id: "t1".into(),
            tool_name: "shell".into(),
            proposed_run_seq: 1,
            approval: Some(crate::model::ApprovalJoin {
                approval_id: "a-1".into(),
                source_approval_id: "src".into(),
                requested_run_seq: 2,
                decision: Some("deny".into()),
                option_id: Some("deny".into()),
                decided_by: Some("client".into()),
                decided_run_seq: Some(2),
                correlation: "sequence".into(),
            }),
            receipt: Some(crate::model::ReceiptJoin {
                receipt_id: "receipt-t1".into(),
                kind: "denial".into(),
                source_form: "standalone".into(),
                outcome: "denied".into(),
                approval_id: Some("a-1".into()),
                run_seq: 3,
            }),
        }],
        ..RunDetail::default()
    };
    let view = build_run_detail(&detail, 0);
    assert_eq!(view.receipts.len(), 1);
    assert_eq!(view.receipts[0].trace.store_seq, Some(7));
    assert_eq!(view.steps[0].state, "denied");
}
