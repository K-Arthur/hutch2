use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::{ApprovalState, PolicyGate};
use hutch_daemon::proposals::records;
use hutch_daemon::store::{
    EventType, RecordDraft, RunStart, Source, Store, TerminalRun, TerminalState, payload,
};
use hutch_daemon::time::now_rfc3339;

use crate::harness::Harness;

const RUN_ID: &str = "run-expiry-proposal";
const PROPOSAL_ID: &str = "proposal-expired-1";
const APPROVAL_ID: &str = "hutch-approval-expired-1";

fn seed_completed_run(store: &Store, now: &str) {
    store
        .start_run(RunStart {
            run_id: RUN_ID.to_string(),
            session_id: Some("sess-expiry".to_string()),
            prompt: "propose then expire".to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: now.to_string(),
        })
        .expect("run start");
    store
        .end_run(&TerminalRun {
            run_id: RUN_ID.to_string(),
            state: TerminalState::Completed,
            detail: "done".to_string(),
            ended_at: now.to_string(),
        })
        .expect("run end");
}

fn seed_expired_proposal(store: &Store, now: &str) {
    let proposed = Json::object(vec![
        ("event", Json::string("proposed")),
        ("proposal_id", Json::string(PROPOSAL_ID)),
        ("run_id", Json::string(RUN_ID)),
        ("kind", Json::string("new_skill")),
        ("target", Json::string("skills/expired-skill")),
    ]);
    records::append_proposed(store, RUN_ID, proposed).expect("proposal record");
    let request = payload::approval_requested(&payload::ApprovalRequested {
        approval_id: APPROVAL_ID,
        source_approval_id: PROPOSAL_ID,
        correlated_tool_call_id: None,
        action_class: "write",
        action_tool: "proposal.skill.create",
        target_kind: "path",
        target_value: "skills/expired-skill",
        kind: None,
        computer: None,
        command: Some("skill draft: expired-skill"),
        summary: "Propose new skill expired-skill",
        summary_truncated: false,
        cost_so_far: payload::Money::unknown(),
        options: vec!["approve_once", "deny"],
        expires_at: "2000-01-01T00:00:00Z",
        policy_reason: Some("park_new_consequential_action"),
        decision_id: Some("policy-decision-expired"),
        requested_at: Some(now),
    });
    store
        .append(RecordDraft::new(
            EventType::ApprovalRequested,
            RUN_ID,
            now.to_string(),
            Source::hutch("policy"),
            request,
        ))
        .expect("approval requested");
}

fn assert_disposed(store: &Store) {
    let records = store.records().expect("records");
    assert!(
        records
            .iter()
            .any(|record| record.get("type").and_then(Json::as_str) == Some("approval.expired"))
    );
    let disposed = records
        .iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:proposals")
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("event"))
                    .and_then(Json::as_str)
                    == Some("disposed")
        })
        .expect("disposed record");
    assert_eq!(
        disposed
            .get("raw")
            .and_then(|raw| raw.get("disposition"))
            .and_then(Json::as_str),
        Some("expired")
    );
}

#[test]
fn an_expired_proposal_leaves_no_file_and_records_disposal() {
    let harness = Harness::new("proposals-expiry", 60);
    let app_data = harness.app_data();
    let store = Arc::new(
        Store::open(hutch_daemon::supervisor::paths::transcript_path(app_data)).expect("store"),
    );
    let now = now_rfc3339();
    seed_completed_run(&store, &now);
    seed_expired_proposal(&store, &now);
    let gate = PolicyGate::open(app_data, Arc::clone(&store)).expect("gate");
    let approvals = gate
        .approvals(Some(ApprovalState::Expired))
        .expect("approvals");
    assert_eq!(approvals.len(), 1);
    assert!(!app_data.join("skills/expired-skill").exists());
    assert_disposed(&store);
    let late = gate.decide(APPROVAL_ID, "approve_once", "test");
    assert!(late.is_err(), "a late approval must fail closed");
    assert!(!app_data.join("skills/expired-skill").exists());
}
