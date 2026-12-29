#[path = "support/mod.rs"]
mod support;

use hutch_daemon::json::Json;
use hutch_daemon::store::payload::{
    self, ApprovalDecided, ApprovalRequested, CostSummary, Money, Receipt, ToolExecuted,
    ToolProposed,
};
use hutch_daemon::store::{
    CostInput, EventType, Reconciliation, RecordDraft, RunStart, Source, Store,
};
use hutch_daemon::supervisor::paths;

use support::TestDir;

fn store(dir: &TestDir) -> Store {
    Store::open(paths::transcript_path(&dir.app_data())).expect("open store")
}

fn start(store: &Store, run_id: &str, bot: &str, occurred_at: &str) {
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
            occurred_at: occurred_at.to_string(),
        })
        .expect("start run");
}

fn append(store: &Store, event_type: EventType, run_id: &str, occurred_at: &str, payload: Json) {
    let mut draft = RecordDraft::new(
        event_type,
        run_id,
        occurred_at,
        Source::hutch("test"),
        payload,
    );
    draft.session_id = Some("session-1".to_string());
    store.append(draft).expect("append event");
}

fn receipt(
    receipt_id: &str,
    tool_call_id: &str,
    approval_id: Option<&str>,
    kind: &str,
    form: &str,
    outcome: &str,
) -> Receipt {
    Receipt {
        receipt_id: receipt_id.to_string(),
        kind: kind.to_string(),
        tool_call_id: tool_call_id.to_string(),
        approval_id: approval_id.map(str::to_string),
        outcome: outcome.to_string(),
        command: Some("echo hi".to_string()),
        target: Some("echo hi".to_string()),
        output: Some("hi".to_string()),
        output_truncated: false,
        recorded_at: "2026-12-11T00:00:02Z".to_string(),
        source_form: form.to_string(),
    }
}

fn request_approval(store: &Store, approval_id: &str, source_id: &str, tool: &str, class: &str) {
    append(
        store,
        EventType::ApprovalRequested,
        "run-1",
        "2026-12-11T00:00:01Z",
        payload::approval_requested(&ApprovalRequested {
            approval_id,
            source_approval_id: source_id,
            correlated_tool_call_id: None,
            action_class: class,
            action_tool: tool,
            target_kind: "command",
            target_value: "echo hi",
            kind: None,
            computer: None,
            command: Some("echo hi"),
            summary: "approval",
            summary_truncated: false,
            cost_so_far: Money::unknown(),
            options: vec!["approve_once", "deny"],
            expires_at: "2026-12-11T01:00:00Z",
            policy_reason: None,
            decision_id: None,
            requested_at: None,
        }),
    );
}

fn decide_approval(store: &Store, approval_id: &str, decision: &str) {
    append(
        store,
        EventType::ApprovalDecided,
        "run-1",
        "2026-12-11T00:00:01Z",
        payload::approval_decided(&ApprovalDecided {
            approval_id,
            decision,
            option_id: "allow-once",
            decided_by: "user",
            decided_at: "2026-12-11T00:00:01Z",
            standing_rule_id: None,
        }),
    );
}

fn propose(store: &Store, tool_call_id: &str, tool: &str, approval_id: &str) {
    append(
        store,
        EventType::ToolProposed,
        "run-1",
        "2026-12-11T00:00:02Z",
        payload::tool_proposed(&ToolProposed {
            tool_call_id,
            tool_name: tool,
            raw_input: Json::object(vec![("command", Json::string("echo hi"))]),
            status: "pending",
            approval_id: Some(approval_id),
            proposed_at: "2026-12-11T00:00:02Z",
        }),
    );
}

fn add_denial_flow(store: &Store) {
    request_approval(store, "zc-out-0", "approval-uuid-0", "http_request", "send");
    decide_approval(store, "zc-out-0", "deny");
    propose(store, "call_resp-0", "http_request", "zc-out-0");
    append(
        store,
        EventType::ReceiptStored,
        "run-1",
        "2026-12-11T00:00:02Z",
        payload::receipt_stored(&receipt(
            "receipt-call_resp-0",
            "call_resp-0",
            Some("zc-out-0"),
            "denial",
            "standalone",
            "denied",
        )),
    );
}

fn add_execution_flow(store: &Store) {
    request_approval(store, "zc-out-1", "approval-uuid-1", "shell", "execute");
    decide_approval(store, "zc-out-1", "approve_once");
    propose(store, "call_resp-1", "shell", "zc-out-1");
    append(
        store,
        EventType::ToolExecuted,
        "run-1",
        "2026-12-11T00:00:03Z",
        payload::tool_executed(&ToolExecuted {
            tool_call_id: "call_resp-1".to_string(),
            tool_name: "shell".to_string(),
            status: "completed".to_string(),
            started_at: "2026-12-11T00:00:03Z".to_string(),
            ended_at: "2026-12-11T00:00:04Z".to_string(),
            output: Some("hi".to_string()),
            output_truncated: false,
            receipt: receipt(
                "receipt-call_resp-1",
                "call_resp-1",
                Some("zc-out-1"),
                "execution",
                "embedded",
                "executed",
            ),
        }),
    );
}

#[test]
fn approvals_join_by_sequence_and_receipts_share_one_shape() {
    let dir = TestDir::new("join");
    let store = store(&dir);
    start(&store, "run-1", "bot", "2026-12-11T00:00:00Z");
    add_denial_flow(&store);
    add_execution_flow(&store);

    let detail = store.run("run-1").expect("detail").expect("run");
    assert_eq!(detail.tool_calls.len(), 2);
    let denied = &detail.tool_calls[0];
    let denied_approval = denied.approval.as_ref().expect("denial approval");
    assert_eq!(denied_approval.approval_id, "zc-out-0");
    assert_eq!(denied_approval.source_approval_id, "approval-uuid-0");
    assert_ne!(denied_approval.approval_id, denied.tool_call_id);
    assert_ne!(denied_approval.source_approval_id, denied.tool_call_id);
    assert_eq!(denied_approval.decision.as_deref(), Some("deny"));
    let denied_receipt = denied.receipt.as_ref().expect("denial receipt");
    assert_eq!(denied_receipt.kind, "denial");
    assert_eq!(denied_receipt.source_form, "standalone");
    let executed = &detail.tool_calls[1];
    let executed_approval = executed.approval.as_ref().expect("execution approval");
    assert_eq!(executed_approval.approval_id, "zc-out-1");
    assert_eq!(executed_approval.source_approval_id, "approval-uuid-1");
    assert_eq!(executed_approval.decision.as_deref(), Some("approve_once"));
    let executed_receipt = executed.receipt.as_ref().expect("execution receipt");
    assert_eq!(executed_receipt.kind, "execution");
    assert_eq!(executed_receipt.source_form, "embedded");
    let json = detail.to_json();
    let calls = json
        .get("tool_calls")
        .and_then(Json::as_array)
        .expect("calls");
    assert_eq!(
        calls[0]
            .get("approval")
            .and_then(|approval| approval.get("correlation"))
            .and_then(Json::as_str),
        Some("sequence")
    );
}

fn tick(cost_id: &str, pricing: Option<hutch_daemon::store::UnitPrices>) -> Json {
    let cost = CostInput {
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
        unit_prices: pricing,
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (payload, _) = payload::budget_tick(&cost, Some(0.000000003), Some(0.000000003));
    payload
}

#[test]
fn unknown_cost_is_never_zero_cost() {
    let dir = TestDir::new("unknown");
    let store = store(&dir);
    start(&store, "run-1", "bot", "2026-12-11T00:00:00Z");
    append(
        &store,
        EventType::BudgetTick,
        "run-1",
        "2026-12-11T00:00:01Z",
        tick("cost-1", None),
    );
    let run = store.runs().expect("runs").pop().expect("run");
    assert_eq!(run.cost.spent_usd(), None);
    assert!(!run.cost.pricing_available());
    assert_eq!(run.cost.unpriced_tokens, 2);
    let rollups = store.rollups().expect("rollups");
    let rollup = rollups.runs.first().expect("run rollup");
    assert_eq!(rollup.total.spent_usd(), None);
    assert!(!rollup.total.pricing_available());
    assert_eq!(rollup.total.priced_tokens, 0);
    assert_eq!(rollup.total.unpriced_tokens, 2);
    let money = run.to_json();
    let cost = money.get("cost").expect("cost");
    assert_eq!(cost.get("known").and_then(Json::as_bool), Some(false));
    assert_eq!(cost.get("amount_usd"), Some(&Json::Null));
}

#[test]
fn run_state_tracks_approvals_and_events_in_sequence() {
    let dir = TestDir::new("states");
    let store = store(&dir);
    start(&store, "run-1", "bot", "2026-12-11T00:00:00Z");
    request_approval(&store, "approval-1", "source-1", "shell", "execute");
    let waiting = store.runs().expect("runs").pop().expect("run");
    assert_eq!(waiting.state, "waiting_approval");
    assert_eq!(waiting.pending_approval_id.as_deref(), Some("approval-1"));
    decide_approval(&store, "approval-1", "approve_once");
    let running = store.runs().expect("runs").pop().expect("run");
    assert_eq!(running.state, "running");
    assert_eq!(running.pending_approval_id, None);
    append(
        &store,
        EventType::RunEnded,
        "run-1",
        "2026-12-11T00:00:03Z",
        payload::run_ended(
            "end_turn",
            "done",
            1,
            true,
            "2026-12-11T00:00:03Z",
            CostSummary::unknown(),
        ),
    );
    let completed = store.runs().expect("runs").pop().expect("run");
    assert_eq!(completed.state, "completed");
    assert!(completed.terminal);
    let detail = store.run("run-1").expect("detail").expect("run");
    let seqs: Vec<u32> = detail
        .events
        .iter()
        .filter_map(|event| event.get("run_seq").and_then(Json::as_u32))
        .collect();
    assert!(seqs.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(detail.next_cursor, None);
}

#[test]
fn run_detail_projects_the_channel_origin_shape() {
    let dir = TestDir::new("run-origin");
    let store = store(&dir);
    store
        .start_run_from(
            RunStart {
                run_id: "run-channel".to_string(),
                session_id: Some("session-channel".to_string()),
                prompt: "summarise the inbox".to_string(),
                bot_id: "hutch".to_string(),
                backend: "zeroclaw".to_string(),
                provider: "provider".to_string(),
                model: "model".to_string(),
                routing_chain: vec![],
                routing_index: 0,
                turn: 1,
                occurred_at: "2026-12-17T00:00:00Z".to_string(),
            },
            "channel:telegram",
        )
        .expect("start channel run");
    store
        .append_unmapped(
            "run-channel",
            "hutch:channel",
            "channel message",
            Json::object(vec![
                ("channel", Json::string("telegram")),
                ("job_chat_id", Json::string("job-channel-1")),
                ("message", Json::string("summarise the inbox")),
            ]),
        )
        .expect("channel message");
    let detail = store.run("run-channel").expect("detail").expect("run");
    let json = detail.to_json();
    let origin = json
        .get("run")
        .and_then(|run| run.get("origin"))
        .expect("run origin");
    assert_eq!(
        origin.get("ref").and_then(Json::as_str),
        Some("channel:telegram")
    );
    assert_eq!(origin.get("kind").and_then(Json::as_str), Some("channel"));
    assert_eq!(
        origin.get("channel").and_then(Json::as_str),
        Some("telegram")
    );
    assert_eq!(
        origin.get("job_chat_id").and_then(Json::as_str),
        Some("job-channel-1")
    );
}
