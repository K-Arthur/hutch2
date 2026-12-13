#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use hutch_daemon::json::{self, Json};
use hutch_daemon::policy::queue::{ParkRequest, PolicyQueue};
use hutch_daemon::policy::{ApprovalState, GateOutcome, PolicyGate, bridge};
use hutch_daemon::store::payload;
use hutch_daemon::store::{
    CostInput, EventType, Reconciliation, RecordDraft, RunStart, Source, Store, UnitPrices,
};
use hutch_daemon::supervisor::paths;
use hutch_policy::Money;

use support::TestDir;

struct Fixture {
    _dir: TestDir,
    app_data: PathBuf,
}

impl Fixture {
    fn new(name: &str, extra: &str) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        std::fs::create_dir_all(app_data.join("policy/profiles")).expect("policy dir");
        let policy = format!(
            r#"{{
              "policy_version": "1.0.0",
              "workspace": "{}",
              "park_ttl_seconds": 60,
              "barred_classes": ["sign"],
              "allowlists": {{
                "paths": [{{"id": "ws", "value": "{}", "auto_allow": false}}],
                "commands": [{{"id": "rm", "value": "rm", "auto_allow": false}}],
                "domains": [{{"id": "stub", "value": "127.0.0.1", "private": true, "auto_allow": false}}]
              }},
              "caps": {extra},
              "profile_by_bot": {{}}
            }}"#,
            workspace.display(),
            workspace.display(),
        );
        std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy file");
        Self {
            _dir: dir,
            app_data,
        }
    }

    fn store(&self) -> Arc<Store> {
        Arc::new(
            Store::open(paths::transcript_path(&self.app_data)).expect("open transcript store"),
        )
    }

    fn start(&self, store: &Store, run_id: &str, session: &str, bot: &str) {
        store
            .start_run(RunStart {
                run_id: run_id.to_string(),
                session_id: Some(session.to_string()),
                prompt: "delete the disposable file".to_string(),
                bot_id: bot.to_string(),
                backend: "zeroclaw".to_string(),
                provider: "provider".to_string(),
                model: "model".to_string(),
                routing_chain: Vec::new(),
                routing_index: 0,
                turn: 1,
                occurred_at: "2026-12-12T00:00:00Z".to_string(),
            })
            .expect("start run");
    }

    fn gate(&self, store: Arc<Store>) -> PolicyGate {
        PolicyGate::open(&self.app_data, store)
    }

    fn permission(&self, summary: &str, tool: &str) -> Json {
        Json::object(vec![
            ("sessionId", Json::string("sess-1")),
            (
                "options",
                Json::Array(vec![
                    Json::object(vec![
                        ("kind", Json::string("allow_once")),
                        ("optionId", Json::string("allow-once")),
                    ]),
                    Json::object(vec![
                        ("kind", Json::string("reject_once")),
                        ("optionId", Json::string("reject-once")),
                    ]),
                ]),
            ),
            (
                "toolCall",
                Json::object(vec![
                    ("toolCallId", Json::string("approval-source-1")),
                    ("rawInput", Json::object(vec![("tool", Json::string(tool))])),
                    (
                        "content",
                        Json::Array(vec![Json::object(vec![(
                            "content",
                            Json::object(vec![("text", Json::string(summary))]),
                        )])]),
                    ),
                ]),
            ),
        ])
    }
}

fn append_tick(store: &Store, run_id: &str, priced: bool) {
    let cost = CostInput {
        cost_id: "cost-1".to_string(),
        generation_id: None,
        serving_endpoint: Some("endpoint".to_string()),
        model: "model".to_string(),
        provider: "provider".to_string(),
        input_tokens: 1,
        output_tokens: 1,
        cached_input_tokens: 0,
        total_tokens: 2,
        unit_prices: priced.then_some(UnitPrices {
            prompt: 0.000001,
            completion: 0.000001,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (payload, _) = payload::budget_tick(&cost, Some(0.000002), Some(0.000002));
    let draft = RecordDraft::new(
        EventType::BudgetTick,
        run_id,
        "2026-12-12T00:00:01Z",
        Source::hutch("test"),
        payload,
    );
    store.append(draft).expect("append budget tick");
}

#[test]
fn a_send_parks_with_reason_cost_and_sequence() {
    let fixture = Fixture::new("gate-park", "{}");
    let store = fixture.store();
    fixture.start(&store, "run-1", "sess-1", "bot-1");
    let gate = fixture.gate(Arc::clone(&store));
    let params = fixture.permission(
        "method: POST, url: http://127.0.0.1:8080/send",
        "http_request",
    );
    let permission = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate");
    let GateOutcome::Parked { decision, approval } = outcome else {
        panic!("a new send must park");
    };
    assert_eq!(decision.decision.as_str(), "park");
    assert_eq!(approval.state, ApprovalState::Pending);
    assert!(approval.run_seq > 0);
    assert!(approval.store_seq > 0);
    assert_eq!(
        approval.policy_reason.as_deref(),
        Some("park_new_consequential_action")
    );
    assert!(decision.receipt.recorded);
    let detail = store.run("run-1").expect("run").expect("detail");
    assert_eq!(detail.run.state, "waiting_approval");
    assert_eq!(
        detail.run.pending_approval_id.as_deref(),
        Some(approval.id.as_str())
    );
    let pending = gate.approvals(Some(ApprovalState::Pending)).expect("queue");
    assert_eq!(pending.len(), 1);
    let denied = gate
        .decide(&approval.id, "deny", "test-harness")
        .expect("deny");
    assert_eq!(denied.state, ApprovalState::Denied);
    assert!(
        gate.approvals(Some(ApprovalState::Pending))
            .expect("queue")
            .is_empty()
    );
}

#[test]
fn a_parked_delete_runs_only_after_its_decision() {
    let fixture = Fixture::new("gate-delete", "{}");
    let store = fixture.store();
    fixture.start(&store, "run-1", "sess-1", "bot-1");
    let gate = fixture.gate(Arc::clone(&store));
    let params = fixture.permission("approved: false, command: rm -f disposable.txt", "shell");
    let permission = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate");
    let GateOutcome::Parked { approval, .. } = outcome else {
        panic!("the delete must park");
    };
    assert_eq!(approval.state, ApprovalState::Pending);
    let approved = gate
        .decide(&approval.id, "approve_once", "test-harness")
        .expect("approve");
    assert_eq!(approved.state, ApprovalState::Approved);
    assert_eq!(approved.decision.as_deref(), Some("approve_once"));
}

#[test]
fn cap_state_recomputes_after_a_restart() {
    let fixture = Fixture::new("gate-cap", r#"{"per_run_usd": 0.000001}"#);
    let store = fixture.store();
    fixture.start(&store, "run-1", "sess-1", "bot-1");
    append_tick(&store, "run-1", true);
    let gate = fixture.gate(Arc::clone(&store));
    let params = fixture.permission("path: notes.txt", "write_file");
    let permission = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate");
    let GateOutcome::Immediate(decision) = outcome else {
        panic!("an over-cap action must not park");
    };
    assert_eq!(decision.decision.as_str(), "deny");
    assert_eq!(decision.reason_code.as_str(), "denied_cap_exceeded");
    drop(gate);
    drop(store);
    let reopened = fixture.store();
    let gate = fixture.gate(Arc::clone(&reopened));
    let outcome = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate after restart");
    let GateOutcome::Immediate(decision) = outcome else {
        panic!("the cap must survive a restart");
    };
    assert_eq!(decision.reason_code.as_str(), "denied_cap_exceeded");
}

#[test]
fn unknown_cost_parks_and_survives_a_restart() {
    let fixture = Fixture::new("gate-unknown", r#"{"per_run_usd": 1.0}"#);
    let store = fixture.store();
    fixture.start(&store, "run-1", "sess-1", "bot-1");
    append_tick(&store, "run-1", false);
    let gate = fixture.gate(Arc::clone(&store));
    let params = fixture.permission("path: notes.txt", "write_file");
    let permission = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate");
    let GateOutcome::Parked { decision, .. } = outcome else {
        panic!("unknown cost must park");
    };
    assert_eq!(decision.reason_code.as_str(), "park_cost_unknown");
    drop(gate);
    drop(store);
    let reopened = fixture.store();
    let gate = fixture.gate(Arc::clone(&reopened));
    let outcome = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate after restart");
    let GateOutcome::Parked { decision, .. } = outcome else {
        panic!("unknown cost must still park after a restart");
    };
    assert_eq!(decision.reason_code.as_str(), "park_cost_unknown");
}

#[test]
fn a_missing_profile_fails_closed_at_the_daemon_boundary() {
    let fixture = Fixture::new("gate-profile", "{}");
    let policy_path = fixture.app_data.join("policy/policy.json");
    let text = std::fs::read_to_string(&policy_path).expect("policy");
    let text = text.replace(
        r#""profile_by_bot": {}"#,
        r#""profile_by_bot": {"bot-1": "missing-profile"}"#,
    );
    std::fs::write(&policy_path, text).expect("rewrite policy");
    let store = fixture.store();
    fixture.start(&store, "run-1", "sess-1", "bot-1");
    let gate = fixture.gate(Arc::clone(&store));
    let params = fixture.permission("path: notes.txt", "read_file");
    let permission = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate");
    let GateOutcome::Immediate(decision) = outcome else {
        panic!("a missing profile must fail closed immediately");
    };
    assert_eq!(decision.decision.as_str(), "deny");
    assert_eq!(decision.reason_code.as_str(), "denied_policy_unavailable");
}

#[test]
fn an_expired_approval_refuses_a_late_decision() {
    let fixture = Fixture::new("gate-expiry", "{}");
    let store = fixture.store();
    fixture.start(&store, "run-1", "sess-1", "bot-1");
    let queue = PolicyQueue::new(Arc::clone(&store));
    let approval = queue
        .enqueue(ParkRequest {
            approval_id: "hutch-approval-expired".to_string(),
            run_id: "run-1".to_string(),
            session_id: Some("sess-1".to_string()),
            action_class: "execute".to_string(),
            action_tool: "shell".to_string(),
            target_kind: "command".to_string(),
            target_value: "rm -f x".to_string(),
            command: None,
            summary: "command: rm -f x".to_string(),
            summary_truncated: false,
            cost_so_far: Money::hutch(0.0),
            source_approval_id: "approval-source-1".to_string(),
            correlated_tool_call_id: None,
            options: vec!["approve_once".to_string(), "deny".to_string()],
            requested_at: "2020-01-01T00:00:00Z".to_string(),
            expires_at: "2020-01-01T00:01:00Z".to_string(),
            decision_id: "decision-1".to_string(),
            policy_reason: "park_new_consequential_action".to_string(),
        })
        .expect("enqueue");
    let shutdown = AtomicBool::new(false);
    let expired = queue.wait_for(&approval.id, 1, &shutdown).expect("wait");
    assert_eq!(expired.state, ApprovalState::Expired);
    let error = queue
        .decide(&approval.id, "approve_once", "test-harness")
        .expect_err("a late decision must be refused");
    assert!(error.contains("expired"), "{error}");
}

#[test]
fn pending_approvals_reload_from_the_store() {
    let fixture = Fixture::new("gate-reload", "{}");
    let store = fixture.store();
    fixture.start(&store, "run-1", "sess-1", "bot-1");
    let gate = fixture.gate(Arc::clone(&store));
    let params = fixture.permission(
        "method: POST, url: http://127.0.0.1:8080/send",
        "http_request",
    );
    let permission = bridge::parse_permission(&params).expect("permission");
    let GateOutcome::Parked { approval, .. } = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate")
    else {
        panic!("must park");
    };
    drop(gate);
    drop(store);
    let reopened = fixture.store();
    let gate = fixture.gate(reopened);
    let pending = gate.approvals(Some(ApprovalState::Pending)).expect("queue");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, approval.id);
    assert_eq!(pending[0].run_seq, approval.run_seq);
}
#[test]
fn the_store_records_the_policy_decision_and_the_approval() {
    let fixture = Fixture::new("gate-records", "{}");
    let store = fixture.store();
    fixture.start(&store, "run-1", "sess-1", "bot-1");
    let gate = fixture.gate(Arc::clone(&store));
    let params = fixture.permission(
        "method: POST, url: http://127.0.0.1:8080/send",
        "http_request",
    );
    let permission = bridge::parse_permission(&params).expect("permission");
    let GateOutcome::Parked { decision, .. } = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate")
    else {
        panic!("must park");
    };
    let records = store.records().expect("records");
    let policy = records
        .iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:policy")
                && record.get("raw").is_some()
        })
        .expect("policy decision record");
    let raw = policy.get("raw").expect("raw");
    assert_eq!(
        raw.get("decision")
            .and_then(|value| value.get("decision_id"))
            .and_then(Json::as_str),
        Some(decision.decision_id.as_str())
    );
    assert!(
        records.iter().any(|record| {
            record.get("type").and_then(Json::as_str) == Some("approval.requested")
        })
    );
    let _ = json::parse(&policy.to_string()).expect("record round trips");
}
