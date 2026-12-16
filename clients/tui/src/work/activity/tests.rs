use super::*;
use crate::model::RunSummary;
use serde_json::json;

#[test]
fn activity_merges_run_records_and_rule_snapshots() {
    let detail = RunDetail {
        run: RunSummary {
            id: "run-1".into(),
            state: "completed".into(),
            terminal: true,
            ..RunSummary::default()
        },
        events: vec![
            json!({
                "type": "approval.requested", "run_seq": 1, "store_seq": 1,
                "occurred_at": "2026-12-15T10:00:00.000Z",
                "payload": {"approval_id": "a-1", "action": {"class": "write", "tool": "write_file"},
                    "target": {"kind": "path", "value": "notes.txt"}}
            }),
            json!({
                "type": "standing_rule", "run_seq": 2, "store_seq": 2,
                "occurred_at": "2026-12-15T10:01:00.000Z",
                "payload": {"event": "used", "rule_id": "rule-1", "uses_delta": 1}
            }),
        ],
        ..RunDetail::default()
    };
    let mut details = BTreeMap::new();
    details.insert("run-1".into(), detail);
    let entries = activity_entries(&details, &[], &[]);
    assert!(
        entries
            .iter()
            .any(|entry| entry.text.contains("approval requested"))
    );
    assert!(entries.iter().any(|entry| entry.text.contains("uses +1")));
}

#[test]
fn approval_and_rule_snapshots_fill_in_when_detail_events_are_absent() {
    let approval = ApprovalView {
        id: "a-1".into(),
        run_id: "run-1".into(),
        state: "pending".into(),
        action: crate::work::approval::ApprovalAction {
            class: "write".into(),
            tool: "write_file".into(),
        },
        target: crate::work::approval::ApprovalTarget {
            value: "notes.txt".into(),
            ..Default::default()
        },
        requested_at: "2026-12-15T09:00:00.000Z".into(),
        ..ApprovalView::default()
    };
    let rule = StandingRule {
        id: "rule-1".into(),
        action_class: "write".into(),
        scope: crate::work::rules::RuleScope {
            kind: "action_class".into(),
            value: "write".into(),
        },
        state: "active".into(),
        created_at: "2026-12-15T08:00:00.000Z".into(),
        updated_at: "2026-12-15T08:00:00.000Z".into(),
        ..StandingRule::default()
    };
    let entries = activity_entries(&BTreeMap::new(), &[approval], &[rule]);
    assert!(
        entries
            .iter()
            .any(|entry| entry.text.contains("approval waiting on you"))
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.text.contains("standing rule created"))
    );
}
