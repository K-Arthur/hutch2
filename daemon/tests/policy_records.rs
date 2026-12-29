#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::{ApprovalState, GateOutcome, PolicyGate, bridge};
use hutch_daemon::store::{RunStart, Store, TerminalRun, TerminalState};
use hutch_daemon::supervisor::paths;

use support::TestDir;

struct Fixture {
    _dir: TestDir,
    app_data: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = TestDir::new("policy-records");
        let workspace = dir.path().join("workspace");
        support::write_policy(&dir.app_data(), &workspace, 60);
        support::write_bot_config(
            &dir.app_data(),
            "bot-1",
            &workspace,
            &["read_file", "write_file", "shell", "http_request"],
        );
        Self {
            app_data: dir.app_data(),
            _dir: dir,
        }
    }

    fn store(&self) -> Arc<Store> {
        Arc::new(
            Store::open(paths::transcript_path(&self.app_data)).expect("open transcript store"),
        )
    }

    fn start(&self, store: &Store, run_id: &str) {
        store
            .start_run(RunStart {
                run_id: run_id.to_string(),
                session_id: Some("sess-1".to_string()),
                prompt: "send the message".to_string(),
                bot_id: "bot-1".to_string(),
                backend: "zeroclaw".to_string(),
                provider: "provider".to_string(),
                model: "model".to_string(),
                routing_chain: Vec::new(),
                routing_index: 0,
                turn: 1,
                occurred_at: hutch_daemon::time::now_rfc3339(),
            })
            .expect("start run");
    }
}

fn permission() -> Json {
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
                (
                    "rawInput",
                    Json::object(vec![("tool", Json::string("http_request"))]),
                ),
                (
                    "content",
                    Json::Array(vec![Json::object(vec![(
                        "content",
                        Json::object(vec![(
                            "text",
                            Json::string("method: POST, url: http://127.0.0.1:8080/send"),
                        )]),
                    )])]),
                ),
            ]),
        ),
    ])
}

#[test]
fn policy_decisions_and_park_fields_are_first_class() {
    let fixture = Fixture::new();
    let store = fixture.store();
    fixture.start(&store, "run-1");
    let gate = PolicyGate::open(&fixture.app_data, Arc::clone(&store)).expect("policy gate");
    let permission = bridge::parse_permission(&permission()).expect("permission");
    let GateOutcome::Parked { decision, approval } = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate")
    else {
        panic!("a new send must park");
    };
    let records = store.records().expect("records");
    let policy = records
        .iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("policy.decision"))
        .expect("policy decision record");
    assert_eq!(
        policy.get("schema_version").and_then(Json::as_str),
        Some(hutch_daemon::store::SCHEMA_VERSION)
    );
    let payload = policy.get("payload").expect("payload");
    assert_eq!(
        payload
            .get("decision")
            .and_then(|value| value.get("decision_id"))
            .and_then(Json::as_str),
        Some(decision.decision_id.as_str())
    );
    assert_eq!(
        payload.get("approval_id").and_then(Json::as_str),
        Some(approval.id.as_str())
    );
    let request = records
        .iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("approval.requested"))
        .expect("approval requested");
    assert_eq!(
        request.get("schema_version").and_then(Json::as_str),
        Some(hutch_daemon::store::SCHEMA_VERSION)
    );
    let payload = request.get("payload").expect("payload");
    assert_eq!(
        payload.get("decision_id").and_then(Json::as_str),
        Some(decision.decision_id.as_str())
    );
    assert_eq!(
        payload.get("policy_reason").and_then(Json::as_str),
        Some("park_new_consequential_action")
    );
    assert!(payload.get("requested_at").and_then(Json::as_str).is_some());
    assert!(
        !records.iter().any(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:policy")
                && record.get("raw").is_some()
        }),
        "a policy decision was written as an unmapped record"
    );
}

#[test]
fn reopening_the_gate_withdraws_an_approval_whose_run_ended() {
    let fixture = Fixture::new();
    let store = fixture.store();
    fixture.start(&store, "run-1");
    let gate = PolicyGate::open(&fixture.app_data, Arc::clone(&store)).expect("policy gate");
    let permission = bridge::parse_permission(&permission()).expect("permission");
    let GateOutcome::Parked { .. } = gate
        .evaluate(&permission, "run-1", &hutch_daemon::time::now_rfc3339())
        .expect("evaluate")
    else {
        panic!("a new send must park");
    };
    store
        .end_run(&TerminalRun {
            run_id: "run-1".to_string(),
            state: TerminalState::Completed,
            detail: "test end".to_string(),
            ended_at: hutch_daemon::time::now_rfc3339(),
        })
        .expect("end run");
    drop(gate);
    drop(store);
    let reopened = fixture.store();
    let gate = PolicyGate::open(&fixture.app_data, Arc::clone(&reopened)).expect("reopen gate");
    let withdrawn = gate
        .approvals(Some(ApprovalState::Withdrawn))
        .expect("approvals");
    assert_eq!(withdrawn.len(), 1);
    let records = reopened.records().expect("records");
    assert!(
        records.iter().any(|record| {
            record.get("type").and_then(Json::as_str) == Some("approval.withdrawn")
        })
    );
}
