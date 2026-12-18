use crate::json::Json;

use super::super::super::queue::ApprovalState;
use super::ApprovalIndex;

fn record(seq: u64, kind: &str, run_id: &str, payload: Json) -> Json {
    Json::object(vec![
        ("store_seq", Json::from(seq)),
        ("run_seq", Json::from(seq as u32)),
        ("run_id", Json::string(run_id)),
        ("type", Json::string(kind)),
        ("occurred_at", Json::string("2026-12-18T00:00:00Z")),
        ("payload", payload),
    ])
}

fn requested(id: &str, reason: Option<&str>, decision_id: Option<&str>) -> Json {
    record(
        2,
        "approval.requested",
        "run-1",
        Json::object(vec![
            ("approval_id", Json::string(id)),
            (
                "action",
                Json::object(vec![
                    ("class", Json::string("write")),
                    ("tool", Json::string("write_file")),
                ]),
            ),
            (
                "target",
                Json::object(vec![
                    ("kind", Json::string("path")),
                    ("value", Json::string("notes/todo.md")),
                ]),
            ),
            ("summary", Json::string("path: notes/todo.md")),
            ("source_approval_id", Json::string("source-1")),
            ("options", Json::Array(vec![Json::string("approve_once")])),
            ("expires_at", Json::string("2030-01-01T00:00:00Z")),
            ("requested_at", Json::string("2026-12-18T00:00:00Z")),
            ("policy_reason", Json::from(reason.map(Json::string))),
            ("decision_id", Json::from(decision_id.map(Json::string))),
        ]),
    )
}

fn unmapped(seq: u64, source: &str, reason: &str, raw: Json) -> Json {
    Json::object(vec![
        ("store_seq", Json::from(seq)),
        ("run_id", Json::string("run-1")),
        ("run_seq", Json::from(seq as u32)),
        ("record_kind", Json::string("unmapped")),
        ("source", Json::string(source)),
        ("reason", Json::string(reason)),
        ("raw", raw),
    ])
}

#[test]
fn later_meta_flag_backend_and_decision_refresh_the_request() {
    let mut index = ApprovalIndex::default();
    index.observe(&requested("a-1", None, None));
    index.observe(&record(
        3,
        "run.started",
        "run-1",
        Json::object(vec![("backend", Json::string("acp"))]),
    ));
    index.observe(&record(
        4,
        "policy.decision",
        "run-1",
        Json::object(vec![
            ("approval_id", Json::string("a-1")),
            (
                "decision",
                Json::object(vec![
                    ("reason_code", Json::string("park_new_consequential_action")),
                    ("decision_id", Json::string("decision-1")),
                ]),
            ),
        ]),
    ));
    index.observe(&unmapped(
        5,
        "hutch:intent",
        "intent flag",
        Json::object(vec![
            ("approval_id", Json::string("a-1")),
            ("reason", Json::string("intent mismatch")),
        ]),
    ));
    index.observe(&record(
        6,
        "approval.decided",
        "run-1",
        Json::object(vec![
            ("approval_id", Json::string("a-1")),
            ("decision", Json::string("approve_once")),
            ("decided_by", Json::string("client")),
            ("decided_at", Json::string("2026-12-18T00:00:01Z")),
        ]),
    ));
    let approval = index.get("a-1", "2026-12-18T00:00:02Z").expect("approval");
    assert_eq!(approval.state, ApprovalState::Approved);
    assert_eq!(approval.backend, "acp");
    assert_eq!(
        approval.policy_reason.as_deref(),
        Some("park_new_consequential_action")
    );
    assert_eq!(approval.decision_id.as_deref(), Some("decision-1"));
    assert_eq!(approval.intent_flag.as_deref(), Some("intent mismatch"));
    assert_eq!(approval.decided_by.as_deref(), Some("client"));
    assert!(index.resolved("a-1"));
    assert_eq!(index.reconcile_candidates("2026-12-18T00:00:02Z").len(), 0);
}

#[test]
fn expiry_is_effective_without_recording_and_legacy_state_wins_as_terminal() {
    let mut index = ApprovalIndex::default();
    let request = requested("a-2", Some("park"), Some("decision-2"));
    index.observe(&request);
    let pending = index.get("a-2", "2026-12-18T00:00:00Z").expect("approval");
    assert_eq!(pending.state, ApprovalState::Pending);
    let expired = index.get("a-2", "2031-01-01T00:00:00Z").expect("approval");
    assert_eq!(expired.state, ApprovalState::Expired);
    assert!(!index.resolved("a-2"));
    assert_eq!(
        index
            .all(Some(ApprovalState::Pending), "2031-01-01T00:00:00Z")
            .len(),
        0
    );
    assert_eq!(
        index
            .all(Some(ApprovalState::Expired), "2031-01-01T00:00:00Z")
            .len(),
        1
    );
    index.observe(&unmapped(
        7,
        "hutch:policy",
        "legacy",
        Json::object(vec![
            ("approval_id", Json::string("a-2")),
            ("state", Json::string("withdrawn")),
        ]),
    ));
    let withdrawn = index.get("a-2", "2026-12-18T00:00:00Z").expect("approval");
    assert_eq!(withdrawn.state, ApprovalState::Withdrawn);
    assert!(index.resolved("a-2"));
}

#[test]
fn pending_bucket_does_not_scan_decided_backlog() {
    let mut index = ApprovalIndex::default();
    index.observe(&requested("a-pending", None, None));
    for seq in 0..25u64 {
        let id = format!("a-decided-{seq}");
        index.observe(&requested(&id, None, None));
        index.observe(&record(
            100 + seq,
            "approval.decided",
            "run-1",
            Json::object(vec![
                ("approval_id", Json::string(&id)),
                ("decision", Json::string("deny")),
            ]),
        ));
    }
    let pending = index.all(Some(ApprovalState::Pending), "2026-12-18T00:00:00Z");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, "a-pending");
    assert_eq!(index.reconcile_candidates("2026-12-18T00:00:00Z").len(), 1);
}
