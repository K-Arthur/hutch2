use serde_json::{Value, json};

pub fn brief_value() -> Value {
    let mut brief = brief_header();
    brief["priorities"] = json!([{
        "line_id": "priority:approval:a-1",
        "kind": "priority",
        "subject_kind": "approval",
        "ref": "approval:a-1",
        "text": "Priority: Waiting approval a-1",
        "source": {"kind": "approval", "id": "a-1", "run_id": "run-wait", "store_seq": 10}
    }]);
    brief["waiting_approvals"] = json!([brief_approval()]);
    brief["overnight_changes"] = json!(brief_overnight_changes());
    brief["standing_rules"] = brief_standing_rules();
    brief["approval_ids"] = json!(["a-1"]);
    brief["records"] = json!([2, 6, 7, 10, 11]);
    brief
}

fn brief_header() -> Value {
    json!({
        "brief_id": "brief:2026-12-16T14:00:00Z",
        "kind": "morning_brief",
        "scheduled_for": "2026-12-16T14:00:00Z",
        "scheduled_for_local": "2026-12-16T07:00:00",
        "timezone": "America/Vancouver",
        "prepared_at": "2026-12-16T14:00:05Z",
        "window_start": "2026-12-15T14:00:00Z",
        "window_end": "2026-12-16T14:00:00Z",
        "skipped_occurrences": 0,
        "no_changes": false,
        "summary": "Morning brief: 1 priorities, 3 overnight changes, 1 waiting approvals."
    })
}

fn brief_approval() -> Value {
    json!({
        "line_id": "approval:a-1",
        "kind": "approval",
        "text": "Waiting approval a-1: path: notes.txt (write on notes.txt).",
        "source": {
            "kind": "approval", "id": "a-1", "run_id": "run-wait", "store_seq": 10,
            "action_class": "write", "action_tool": "write_file",
            "target_kind": "path", "target_value": "notes.txt",
            "summary": "path: notes.txt", "requested_at": "2026-12-16T14:00:00Z",
            "expires_at": "2026-12-16T14:10:00Z",
            "policy_reason": "park_new_consequential_action"
        }
    })
}

fn brief_overnight_changes() -> Vec<Value> {
    vec![
        json!({
            "line_id": "change:diff-1:added:fresh.txt",
            "kind": "watcher_change",
            "text": "folder watched-docs: added fresh.txt",
            "source": {
                "kind": "folder", "id": "fresh.txt", "watcher_id": "watched-docs",
                "path": "/tmp/watched/fresh.txt", "change": "added",
                "diff_id": "diff-1", "store_seq": 11,
                "observed_at": "2026-12-16T05:05:00Z"
            }
        }),
        json!({
            "line_id": "digest:digest:2026-12-16T14:00:00Z:run:run-sched",
            "kind": "overnight_run",
            "text": "Overnight run run-sched (alpha) ended failed.",
            "source": {
                "kind": "run", "id": "run-sched",
                "digest_id": "digest:2026-12-16T14:00:00Z",
                "store_seq": 2, "run_records": [1, 2]
            }
        }),
        json!({
            "line_id": "digest:digest:2026-12-16T14:00:00Z:run:run-private",
            "kind": "overnight_run",
            "text": "Overnight run run-private ended completed.",
            "source": {
                "kind": "run", "id": "run-private",
                "digest_id": "digest:2026-12-16T14:00:00Z", "store_seq": 99
            }
        }),
    ]
}

fn brief_standing_rules() -> Value {
    json!({
        "line_id": "standing-rule-audit:2026-12-16T14:00:00Z",
        "kind": "standing_rule_audit",
        "text": "Standing rules in the last 24 hours: 1 created, 0 used, 0 expired, 1 revoked.",
        "source": {
            "kind": "standing_rule", "id": "standing-rules:window",
            "rule_ids": ["rule-1"], "records": [6, 7],
            "window_start": "2026-12-15T14:00:00Z", "window_end": "2026-12-16T14:00:00Z"
        }
    })
}
