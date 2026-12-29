use hutch_daemon::json::Json;
use hutch_daemon::scheduler::{Timezone, parse_utc};
use hutch_daemon::store::payload::{self, ApprovalRequested, Money};
use hutch_daemon::store::{
    CostInput, Direction, EventType, Reconciliation, RecordDraft, RunStart, Source, SourceKind,
    Store, TerminalRun, TerminalState, UnitPrices,
};

use super::harness::Harness;

pub const ALPHA_RUN: &str = "run-alpha";
pub const BETA_RUN: &str = "run-beta";
pub const PRIVATE_RUN: &str = "private-secret-run-1";
pub const DIGEST_AT: &str = "2026-12-12T07:00:00Z";
pub const DIGEST_ARM_AT: &str = "2026-12-11T23:00:00Z";

pub fn seed(harness: &Harness) {
    let store = harness.open_store();
    start_and_end(
        &store,
        ALPHA_RUN,
        "alpha",
        "2026-12-11T23:30:00Z",
        "2026-12-11T23:35:00Z",
    );
    append_approval(&store, ALPHA_RUN, "2026-12-11T23:31:00Z", "write");
    append_public_tick(
        &store,
        ALPHA_RUN,
        "2026-12-11T23:32:00Z",
        cost("cost-alpha-1", 3, Some(0.000000001)),
    );
    append_private_tick(
        &store,
        PRIVATE_RUN,
        "alpha",
        "2026-12-11T23:45:00Z",
        cost("cost-private-1", 2, Some(0.000000001)),
    );
    start_and_end(
        &store,
        BETA_RUN,
        "beta",
        "2026-12-12T00:30:00Z",
        "2026-12-12T00:35:00Z",
    );
    append_public_tick(
        &store,
        BETA_RUN,
        "2026-12-12T00:32:00Z",
        cost("cost-beta-1", 10, None),
    );
}

pub fn write_digest_schedule(harness: &Harness) {
    let epoch = parse_utc(DIGEST_AT).expect("digest epoch");
    let zone = Timezone::load("America/Vancouver").expect("zone");
    let local = zone.local(epoch);
    let expression = format!(
        "{} {} {} {} *",
        local.minute, local.hour, local.day, local.month
    );
    let directory = harness.app_data().join("scheduler");
    std::fs::create_dir_all(&directory).expect("scheduler dir");
    let value = Json::object(vec![
        ("expression", Json::string(expression)),
        ("timezone", Json::string("America/Vancouver")),
    ]);
    std::fs::write(directory.join("digest.json"), value.to_string()).expect("digest config");
}

fn cost(cost_id: &str, tokens: u64, price: Option<f64>) -> CostInput {
    CostInput {
        cost_id: cost_id.to_string(),
        generation_id: None,
        serving_endpoint: Some("Sail Research".to_string()),
        model: "model".to_string(),
        provider: "openrouter".to_string(),
        input_tokens: tokens,
        output_tokens: 0,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: tokens,
        unit_prices: price.map(|prompt| UnitPrices {
            prompt,
            completion: 0.0,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    }
}

fn start_and_end(store: &Store, run_id: &str, bot: &str, start: &str, end: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some(format!("session-{run_id}")),
            prompt: "seeded".to_string(),
            bot_id: bot.to_string(),
            backend: "zeroclaw".to_string(),
            provider: "openrouter".to_string(),
            model: "model".to_string(),
            routing_chain: vec![],
            routing_index: 0,
            turn: 1,
            occurred_at: start.to_string(),
        })
        .expect("start run");
    store
        .end_run(&TerminalRun {
            run_id: run_id.to_string(),
            state: TerminalState::Completed,
            detail: "seeded".to_string(),
            ended_at: end.to_string(),
        })
        .expect("end run");
}

fn append_approval(store: &Store, run_id: &str, occurred_at: &str, class: &str) {
    let payload = payload::approval_requested(&ApprovalRequested {
        approval_id: "approval-seeded-1",
        source_approval_id: "source-1",
        correlated_tool_call_id: None,
        action_class: class,
        action_tool: "write_file",
        target_kind: "path",
        target_value: "notes.txt",
        kind: None,
        computer: None,
        command: None,
        summary: "path: notes.txt",
        summary_truncated: false,
        cost_so_far: Money::hutch(0.0),
        options: vec!["approve_once", "deny"],
        expires_at: "2026-12-11T23:40:00Z",
        policy_reason: Some("park_new_consequential_action"),
        decision_id: Some("decision-seeded-1"),
        requested_at: Some(occurred_at),
    });
    store
        .append(RecordDraft::new(
            EventType::ApprovalRequested,
            run_id,
            occurred_at,
            Source::hutch("test"),
            payload,
        ))
        .expect("append approval");
}

fn append_public_tick(store: &Store, run_id: &str, occurred_at: &str, cost: CostInput) {
    let (payload, _) = payload::budget_tick(&cost, None, None);
    store
        .append(RecordDraft::new(
            EventType::BudgetTick,
            run_id,
            occurred_at,
            Source::hutch("test"),
            payload,
        ))
        .expect("append public tick");
}

fn append_private_tick(
    store: &Store,
    run_id: &str,
    bot_id: &str,
    occurred_at: &str,
    cost: CostInput,
) {
    let (cost_json, total) = cost.record();
    let payload =
        payload::budget_tick_with_bot(cost_json, total.spent_usd(), total.spent_usd(), bot_id);
    store
        .append(RecordDraft::new(
            EventType::BudgetTick,
            run_id,
            occurred_at,
            Source {
                kind: SourceKind::Provider,
                reference: "openrouter".to_string(),
                seq: Some(1),
                direction: Some(Direction::In),
            },
            payload,
        ))
        .expect("append private tick");
}

pub fn assert_bucket_near(bucket: &Json, key: &str, expected: f64) {
    let value = bucket
        .get(key)
        .and_then(Json::as_f64)
        .unwrap_or_else(|| panic!("missing {key} in {bucket}"));
    assert!(
        (value - expected).abs() < 1e-12,
        "{key}: got {value}, expected {expected}"
    );
}
