#[path = "support/mod.rs"]
mod support;

use hutch_daemon::json::Json;
use hutch_daemon::store::payload;
use hutch_daemon::store::{
    CostInput, EventType, Reconciliation, RecordDraft, RunStart, Source, Store, UnitPrices,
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

fn tick(cost_id: &str) -> Json {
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
        unit_prices: Some(UnitPrices {
            prompt: 0.000000001,
            completion: 0.000000002,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (payload, _) = payload::budget_tick(&cost, Some(0.000000003), Some(0.000000003));
    payload
}

fn scenario() -> (TestDir, Store) {
    let dir = TestDir::new("rollups");
    let store = store(&dir);
    start(&store, "run-a", "alpha", "2026-12-11T00:00:00Z");
    start(&store, "run-b", "beta", "2026-12-12T00:00:00Z");
    for cost_id in ["cost-a1", "cost-a2"] {
        append(
            &store,
            EventType::BudgetTick,
            "run-a",
            "2026-12-11T00:00:01Z",
            tick(cost_id),
        );
    }
    append(
        &store,
        EventType::BudgetTick,
        "run-b",
        "2026-12-12T00:00:01Z",
        tick("cost-b1"),
    );
    (dir, store)
}

#[test]
fn rollups_group_by_run_and_day() {
    let (_dir, store) = scenario();
    let rollups = store.rollups().expect("rollups");
    let run_a = rollups
        .runs
        .iter()
        .find(|rollup| rollup.scope_id == "run-a")
        .expect("run a");
    assert_eq!(run_a.total.pico_usd, 6_000);
    assert_eq!(run_a.total.priced_tokens, 4);
    let day_11 = rollups
        .days
        .iter()
        .find(|rollup| rollup.scope_id == "2026-12-11")
        .expect("day 11");
    assert_eq!(day_11.total.pico_usd, 6_000);
    let day_12 = rollups
        .days
        .iter()
        .find(|rollup| rollup.scope_id == "2026-12-12")
        .expect("day 12");
    assert_eq!(day_12.total.pico_usd, 3_000);
    let runs = store.runs().expect("runs");
    assert_eq!(runs[0].run_id, "run-b", "newest first");
    let run_a_view = runs
        .iter()
        .find(|run| run.run_id == "run-a")
        .expect("run a");
    assert_eq!(run_a_view.cost.pico_usd, 6_000);
}

#[test]
fn rollups_group_by_bot() {
    let (_dir, store) = scenario();
    let rollups = store.rollups().expect("rollups");
    let alpha = rollups
        .bots
        .iter()
        .find(|rollup| rollup.scope_id == "alpha")
        .expect("alpha");
    assert_eq!(alpha.total.pico_usd, 6_000);
    let beta = rollups
        .bots
        .iter()
        .find(|rollup| rollup.scope_id == "beta")
        .expect("beta");
    assert_eq!(beta.total.pico_usd, 3_000);
}
