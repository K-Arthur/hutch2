#[path = "support/mod.rs"]
mod support;

use hutch_daemon::json::Json;
use hutch_daemon::store::payload::{
    self, ApprovalDecided, ApprovalRequested, CostSummary, Receipt, ToolExecuted, ToolProposed,
};
use hutch_daemon::store::{
    CostInput, EventType, Money, Reconciliation, RecordDraft, RunStart, Source, Store, StoreError,
    TerminalRun, TerminalState, UnitPrices,
};
use hutch_daemon::supervisor::paths;

use support::TestDir;

fn store(dir: &TestDir) -> Store {
    Store::open(paths::transcript_path(&dir.app_data())).expect("open store")
}

fn start(store: &Store, run_id: &str, bot: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("session-1".to_string()),
            prompt: "test prompt".to_string(),
            bot_id: bot.to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: vec![],
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-11T00:00:00Z".to_string(),
        })
        .expect("start run");
}

fn append(store: &Store, event_type: EventType, run_id: &str, payload: Json) -> Json {
    let mut draft = RecordDraft::new(
        event_type,
        run_id,
        "2026-12-11T00:00:01Z",
        Source::hutch("test"),
        payload,
    );
    draft.session_id = Some("session-1".to_string());
    store.append(draft).expect("append event")
}

fn receipt(kind: &str, form: &str, outcome: &str) -> Receipt {
    Receipt {
        receipt_id: format!("receipt-{kind}"),
        kind: kind.to_string(),
        tool_call_id: "call-1".to_string(),
        approval_id: Some("approval-1".to_string()),
        outcome: outcome.to_string(),
        command: Some("echo hi".to_string()),
        target: Some("echo hi".to_string()),
        output: Some("hi".to_string()),
        output_truncated: false,
        recorded_at: "2026-12-11T00:00:02Z".to_string(),
        source_form: form.to_string(),
    }
}

fn cost_input(cost_id: &str, prices: Option<UnitPrices>) -> CostInput {
    CostInput {
        cost_id: cost_id.to_string(),
        generation_id: None,
        serving_endpoint: Some("endpoint".to_string()),
        model: "model".to_string(),
        provider: "provider".to_string(),
        input_tokens: 1,
        output_tokens: 1,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 2,
        unit_prices: prices,
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    }
}

fn append_approval_flow(store: &Store) {
    append(
        store,
        EventType::ToolProposed,
        "run-1",
        payload::tool_proposed(&ToolProposed {
            tool_call_id: "call-1",
            tool_name: "shell",
            raw_input: Json::object(vec![("command", Json::string("echo hi"))]),
            status: "pending",
            approval_id: Some("approval-1"),
            proposed_at: "2026-12-11T00:00:01Z",
        }),
    );
    append(
        store,
        EventType::ApprovalRequested,
        "run-1",
        payload::approval_requested(&ApprovalRequested {
            approval_id: "approval-1",
            source_approval_id: "approval-source-1",
            correlated_tool_call_id: None,
            action_class: "execute",
            action_tool: "shell",
            target_kind: "command",
            target_value: "echo hi",
            command: Some("echo hi"),
            summary: "run echo hi",
            summary_truncated: false,
            cost_so_far: Money::unknown(),
            options: vec!["approve_once", "deny"],
            expires_at: "2026-12-11T01:00:00Z",
            policy_reason: None,
            decision_id: None,
            requested_at: None,
        }),
    );
    append(
        store,
        EventType::ApprovalDecided,
        "run-1",
        payload::approval_decided(&ApprovalDecided {
            approval_id: "approval-1",
            decision: "approve_once",
            option_id: "allow-once",
            decided_by: "user",
            decided_at: "2026-12-11T00:00:01Z",
            standing_rule_id: None,
        }),
    );
}

fn append_receipts(store: &Store) {
    append(
        store,
        EventType::ToolExecuted,
        "run-1",
        payload::tool_executed(&ToolExecuted {
            tool_call_id: "call-1".to_string(),
            tool_name: "shell".to_string(),
            status: "completed".to_string(),
            started_at: "2026-12-11T00:00:01Z".to_string(),
            ended_at: "2026-12-11T00:00:02Z".to_string(),
            output: Some("hi".to_string()),
            output_truncated: false,
            receipt: receipt("execution", "embedded", "executed"),
        }),
    );
    append(
        store,
        EventType::ReceiptStored,
        "run-1",
        payload::receipt_stored(&receipt("denial", "standalone", "denied")),
    );
}

fn append_cost_and_end(store: &Store) {
    let (tick, _) = payload::budget_tick(
        &cost_input(
            "cost-1",
            Some(UnitPrices {
                prompt: 0.000000001,
                completion: 0.000000002,
                cache_read: 0.0,
            }),
        ),
        Some(0.000000003),
        Some(0.000000003),
    );
    append(store, EventType::BudgetTick, "run-1", tick);
    append(
        store,
        EventType::RunEnded,
        "run-1",
        payload::run_ended(
            "end_turn",
            "done",
            1,
            true,
            "2026-12-11T00:00:03Z",
            CostSummary::unknown(),
        ),
    );
}

#[test]
fn all_eight_event_types_append_and_validate() {
    let dir = TestDir::new("eight");
    let store = store(&dir);
    start(&store, "run-1", "bot");
    append_approval_flow(&store);
    append_receipts(&store);
    append_cost_and_end(&store);
    let records = store.records().expect("records");
    assert_eq!(records.len(), 8);
    let types: Vec<&str> = records
        .iter()
        .filter_map(|record| record.get("type").and_then(Json::as_str))
        .collect();
    assert_eq!(
        types,
        vec![
            "run.started",
            "tool.proposed",
            "approval.requested",
            "approval.decided",
            "tool.executed",
            "receipt.stored",
            "budget.tick",
            "run.ended",
        ]
    );
    for (index, record) in records.iter().enumerate() {
        assert_eq!(
            record.get("store_seq").and_then(Json::as_u64),
            Some(index as u64 + 1)
        );
    }
}

#[test]
fn appends_never_rewrite_existing_bytes() {
    let dir = TestDir::new("append");
    let path = paths::transcript_path(&dir.app_data());
    let store = store(&dir);
    start(&store, "run-1", "bot");
    append(
        &store,
        EventType::ToolProposed,
        "run-1",
        payload::tool_proposed(&ToolProposed {
            tool_call_id: "call-1",
            tool_name: "shell",
            raw_input: Json::object(vec![]),
            status: "pending",
            approval_id: None,
            proposed_at: "2026-12-11T00:00:01Z",
        }),
    );
    let before = std::fs::read(&path).expect("read before");
    let (tick, _) = payload::budget_tick(
        &cost_input(
            "cost-1",
            Some(UnitPrices {
                prompt: 0.000000001,
                completion: 0.000000002,
                cache_read: 0.0,
            }),
        ),
        Some(0.000000003),
        Some(0.000000003),
    );
    append(&store, EventType::BudgetTick, "run-1", tick);
    let after = std::fs::read(&path).expect("read after");
    assert!(after.starts_with(&before));
    assert!(after.len() > before.len());
    drop(store);

    let reopened = Store::open(&path).expect("reopen");
    assert_eq!(reopened.records().expect("records").len(), 3);
    start(&reopened, "run-2", "bot");
    assert_eq!(
        reopened.records().expect("records")[3]
            .get("event_id")
            .and_then(Json::as_str),
        Some("evt-000004")
    );
}

#[test]
fn unmapped_records_keep_the_full_raw_entry() {
    let dir = TestDir::new("unmapped");
    let store = store(&dir);
    let raw = Json::object(vec![
        ("source", Json::string("acp.trace:1:out")),
        ("reason", Json::string("handshake")),
        (
            "raw",
            Json::object(vec![("method", Json::string("initialize"))]),
        ),
    ]);
    store
        .append_unmapped(
            "session:session-1",
            "acp.trace:1:out",
            "handshake",
            raw.clone(),
        )
        .expect("append unmapped");
    let records = store.records().expect("records");
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!(
        record.get("record_kind").and_then(Json::as_str),
        Some("unmapped")
    );
    assert_eq!(record.get("mapped").and_then(Json::as_bool), Some(false));
    assert_eq!(record.get("raw"), Some(&raw));
    assert_eq!(
        record.get("run_id").and_then(Json::as_str),
        Some("session:session-1")
    );
}

#[test]
fn a_run_ends_once_and_only_after_it_starts() {
    let dir = TestDir::new("terminal");
    let store = store(&dir);
    let end = TerminalRun {
        run_id: "run-1".to_string(),
        state: TerminalState::Completed,
        detail: "done".to_string(),
        ended_at: "2026-12-11T00:00:03Z".to_string(),
    };
    assert!(matches!(
        store.end_run(&end),
        Err(StoreError::UnknownRun(_))
    ));
    start(&store, "run-1", "bot");
    assert!(store.end_run(&end).expect("end"));
    let records = store.records().expect("records");
    assert_eq!(records.len(), 3);
    assert!(!store.end_run(&end).expect("second end"));
    assert_eq!(store.records().expect("records").len(), 3);
    let runs = store.runs().expect("runs");
    assert_eq!(runs[0].state, "completed");
    assert!(runs[0].terminal);
    assert_eq!(runs[0].stop_reason.as_deref(), Some("end_turn"));
}

#[test]
fn malformed_events_are_rejected_without_writing() {
    let dir = TestDir::new("invalid");
    let store = store(&dir);
    let draft = RecordDraft::new(
        EventType::RunStarted,
        "run-1",
        "2026-12-11T00:00:00Z",
        Source::hutch("test"),
        Json::object(vec![]),
    );
    assert!(matches!(store.append(draft), Err(StoreError::Invalid(_))));
    assert!(store.records().expect("records").is_empty());
    let end = RecordDraft::new(
        EventType::RunEnded,
        "run-2",
        "2026-12-11T00:00:03Z",
        Source::hutch("test"),
        payload::run_ended(
            "end_turn",
            "",
            0,
            true,
            "2026-12-11T00:00:03Z",
            CostSummary::unknown(),
        ),
    );
    assert!(matches!(store.append(end), Err(StoreError::UnknownRun(_))));
}

#[test]
fn a_reopened_store_continues_the_sequence() {
    let dir = TestDir::new("reopen");
    let path = paths::transcript_path(&dir.app_data());
    {
        let store = Store::open(&path).expect("open");
        start(&store, "run-1", "bot");
    }
    let store = Store::open(&path).expect("reopen");
    assert_eq!(store.runs().expect("runs").len(), 1);
    append(
        &store,
        EventType::ToolProposed,
        "run-1",
        payload::tool_proposed(&ToolProposed {
            tool_call_id: "call-1",
            tool_name: "shell",
            raw_input: Json::object(vec![]),
            status: "pending",
            approval_id: None,
            proposed_at: "2026-12-11T00:00:01Z",
        }),
    );
    let detail = store.run("run-1").expect("detail").expect("run");
    assert_eq!(detail.events.len(), 2);
    assert_eq!(detail.unmapped.len(), 0);
}

#[test]
fn a_transcript_cut_off_mid_record_still_refuses_to_open() {
    // The open waits briefly for an append in flight (see store/settle.rs). A
    // tail that never completes is crash damage and must still be reported.
    let dir = TestDir::new("cut-off-tail");
    let path = paths::transcript_path(&dir.app_data());
    {
        let store = store(&dir);
        start(&store, "run-1", "default");
    }
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("append");
    std::io::Write::write_all(&mut file, b"{\"schema_version\":\"1.4.0\",\"seq\"").expect("cut");
    match Store::open(&path) {
        Err(StoreError::Invalid(message)) => {
            assert!(message.contains("partial record"), "{message}");
        }
        Err(other) => panic!("wrong error for a cut-off tail: {other:?}"),
        Ok(_) => panic!("a transcript with a cut-off tail must not open"),
    }
}
