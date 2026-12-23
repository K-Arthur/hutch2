#[path = "policy_caps_fixture/mod.rs"]
mod fixture;
#[path = "support/mod.rs"]
mod support;

use std::sync::Arc;

use hutch_daemon::policy::{GateOutcome, bridge};
use hutch_daemon::store::payload;
use hutch_daemon::store::{
    CostInput, EventType, Reconciliation, RecordDraft, Source, Store, rounded_usd,
};

use support::TestDir;

fn gate_for(dir: &TestDir, store: Arc<Store>, caps: &str) -> hutch_daemon::policy::PolicyGate {
    fixture::gate(&dir.app_data(), &dir.path().join("workspace"), store, caps)
}

fn deny_rule(
    dir: &TestDir,
    store: Arc<Store>,
    caps: &str,
    run_id: &str,
    session: &str,
    tool: &str,
    summary: &str,
) -> String {
    let gate = gate_for(dir, store, caps);
    let params = fixture::permission(session, tool, summary);
    let parsed = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&parsed, run_id, "2026-12-11T23:59:59Z")
        .expect("evaluate");
    let GateOutcome::Immediate(decision) = outcome else {
        panic!("an over-cap action must not park");
    };
    assert_eq!(decision.decision.as_str(), "deny");
    assert_eq!(decision.reason_code.as_str(), "denied_cap_exceeded");
    decision.matched_rule.id.unwrap_or_default()
}

#[test]
fn the_run_cost_is_the_cap_input() {
    let dir = TestDir::new("caps-run");
    let store = Arc::new(fixture::seeded_store(&dir.app_data()));
    let run = store
        .runs()
        .expect("runs")
        .into_iter()
        .find(|run| run.run_id.ends_with("-t1"))
        .expect("first run");
    assert_eq!(
        rounded_usd(run.cost.spent_usd().expect("priced")),
        0.00012408
    );
    let rule = deny_rule(
        &dir,
        Arc::clone(&store),
        r#"{"per_run_usd": 0.0001}"#,
        &run.run_id,
        run.session_id.as_deref().expect("session"),
        "write_file",
        "path: notes.txt",
    );
    assert_eq!(rule, "per_run_usd");
}

#[test]
fn the_day_total_is_the_per_day_cap_input() {
    let dir = TestDir::new("caps-day");
    let store = Arc::new(fixture::seeded_store(&dir.app_data()));
    let day = store
        .rollups()
        .expect("rollups")
        .days
        .into_iter()
        .find(|rollup| rollup.scope_id == "2026-12-11")
        .expect("day");
    assert_eq!(
        rounded_usd(day.total.spent_usd().expect("priced")),
        0.00015904
    );
    let run = store
        .runs()
        .expect("runs")
        .into_iter()
        .find(|run| run.run_id.ends_with("-t1"))
        .expect("first run");
    let rule = deny_rule(
        &dir,
        Arc::clone(&store),
        r#"{"per_day_usd": 0.0001}"#,
        &run.run_id,
        run.session_id.as_deref().expect("session"),
        "write_file",
        "path: notes.txt",
    );
    assert_eq!(rule, "per_day_usd");
}

#[test]
fn a_per_class_cap_uses_the_store_attribution() {
    let dir = TestDir::new("caps-class");
    let store = Arc::new(fixture::seeded_store(&dir.app_data()));
    let run = store
        .runs()
        .expect("runs")
        .into_iter()
        .find(|run| run.run_id.ends_with("-t2"))
        .expect("second run");
    let gate = gate_for(
        &dir,
        Arc::clone(&store),
        r#"{"per_action_class_usd": {"delete": 0.000001}}"#,
    );
    let params = fixture::permission(
        run.session_id.as_deref().expect("session"),
        "shell",
        "approved: false, command: rm -f disposable.txt",
    );
    let parsed = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&parsed, &run.run_id, "2026-12-11T23:59:59Z")
        .expect("evaluate");
    let GateOutcome::Immediate(decision) = outcome else {
        panic!("an over-cap action must not park");
    };
    assert_eq!(decision.reason_code.as_str(), "denied_cap_exceeded");
    assert_eq!(
        decision.matched_rule.id.as_deref(),
        Some("per_action_class_usd")
    );
}

fn append_unknown_tick(store: &Store, run_id: &str) {
    let cost = CostInput {
        cost_id: "unknown-cost".to_string(),
        generation_id: None,
        serving_endpoint: None,
        model: "unpriced-model".to_string(),
        provider: "provider".to_string(),
        input_tokens: 100,
        output_tokens: 10,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 110,
        unit_prices: None,
        provider_cost_usd: Some(0.0),
        reconciliation: Reconciliation::Unavailable,
    };
    let (payload, _) = payload::budget_tick(&cost, Some(0.0), Some(0.0));
    let draft = RecordDraft::new(
        EventType::BudgetTick,
        run_id,
        "2026-12-11T23:59:58Z",
        Source::hutch("test"),
        payload,
    );
    store.append(draft).expect("append unknown-cost tick");
}

#[test]
fn a_cap_does_not_admit_an_unknown_cost_as_zero() {
    let dir = TestDir::new("caps-unknown");
    let store = Arc::new(fixture::seeded_store(&dir.app_data()));
    let run = store
        .runs()
        .expect("runs")
        .into_iter()
        .find(|run| run.run_id.ends_with("-t1"))
        .expect("first run");
    append_unknown_tick(&store, &run.run_id);
    let gate = gate_for(&dir, Arc::clone(&store), r#"{"per_run_usd": 0.5}"#);
    let params = fixture::permission(
        run.session_id.as_deref().expect("session"),
        "write_file",
        "path: notes.txt",
    );
    let parsed = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&parsed, &run.run_id, "2026-12-11T23:59:59Z")
        .expect("evaluate");
    let GateOutcome::Parked { decision, .. } = outcome else {
        panic!("unknown cost under a cap must park, never be admitted as zero");
    };
    assert_eq!(decision.reason_code.as_str(), "park_cost_unknown");
    assert!(decision.approval.is_some());
}
