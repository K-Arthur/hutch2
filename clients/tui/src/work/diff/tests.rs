use super::*;
use crate::model::{RunDetail, RunSummary};
use serde_json::json;

#[test]
fn diff_is_derived_from_records_and_names_the_gap() {
    let detail = RunDetail {
        run: RunSummary {
            id: "run-1".into(),
            state: "completed".into(),
            terminal: true,
            ..RunSummary::default()
        },
        events: vec![
            json!({
                "type": "tool.proposed", "run_seq": 1, "store_seq": 2,
                "payload": {
                    "tool_call_id": "t1", "tool_name": "edit_file",
                    "raw_input": {"path": "src/lib.rs",
                        "old_string": "let a = 1;", "new_string": "let a = 2;\nlet b = 3;"}
                }
            }),
            json!({
                "type": "tool.executed", "run_seq": 3, "store_seq": 4,
                "payload": {
                    "tool_call_id": "t1", "tool_name": "edit_file",
                    "receipt": {"receipt_id": "receipt-t1", "kind": "execution",
                        "outcome": "executed", "approval_id": null,
                        "tool_call_id": "t1", "source_form": "embedded"}
                }
            }),
        ],
        ..RunDetail::default()
    };
    let view = build_diff(&detail, &[]);
    assert!(!view.artifact_available);
    assert!(view.note.contains("S1.11") && view.note.contains("not on this daemon build"));
    assert_eq!(view.entries.len(), 1);
    let entry = &view.entries[0];
    assert_eq!(entry.path, "src/lib.rs");
    assert_eq!(entry.state, "done");
    assert_eq!(entry.additions, Some(2));
    assert_eq!(entry.deletions, Some(1));
    assert!(
        entry
            .lines
            .iter()
            .any(|line| matches!(line, DiffLine::Add(_)))
    );
}

#[test]
fn read_and_unrelated_tools_are_not_changes() {
    assert!(!is_change_tool("file.read", &json!({"path": "a.txt"})));
    assert!(is_change_tool(
        "write_file",
        &json!({"path": "a.txt", "content": "x"})
    ));
    assert!(is_change_tool("file.delete", &json!({"path": "a.txt"})));
}

#[test]
fn proposed_change_without_receipt_is_not_claimed_done() {
    let detail = RunDetail {
        run: RunSummary {
            id: "run-1".into(),
            state: "interrupted".into(),
            terminal: true,
            ..RunSummary::default()
        },
        events: vec![json!({
            "type": "tool.proposed", "run_seq": 1, "store_seq": 2,
            "payload": {"tool_call_id": "t1", "tool_name": "write_file",
                "raw_input": {"path": "notes.txt", "content": "one\ntwo"}}
        })],
        ..RunDetail::default()
    };
    let view = build_diff(&detail, &[]);
    assert_eq!(view.entries[0].state, "proposed · no execution record");
    assert!(view.entries[0].approval.contains("no approval"));
}
