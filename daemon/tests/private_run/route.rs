use hutch_daemon::json::Json;
use hutch_daemon::private::record_private_cost;
use hutch_daemon::store::{CostInput, Reconciliation, UnitPrices};

use crate::harness::{APPROVAL_SCRIPT, Harness};

fn cost(tokens: u64, price: f64) -> CostInput {
    CostInput {
        cost_id: "cost-private-route-1".to_string(),
        generation_id: None,
        serving_endpoint: Some("private-route-endpoint".to_string()),
        model: "cloud-model".to_string(),
        provider: "openrouter".to_string(),
        input_tokens: tokens,
        output_tokens: 0,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: tokens,
        unit_prices: Some(UnitPrices {
            prompt: price,
            completion: 0.0,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    }
}

fn bucket<'a>(value: &'a Json, key: &str, scope_id: &str) -> &'a Json {
    value
        .get(key)
        .and_then(Json::as_array)
        .expect(key)
        .iter()
        .find(|item| item.get("scope_id").and_then(Json::as_str) == Some(scope_id))
        .unwrap_or_else(|| panic!("missing {key} bucket {scope_id}"))
}

fn assert_route_has_cost_only(spend: &Json, run_id: &str, day: &str) {
    let total = spend.get("totals").expect("totals");
    assert_eq!(
        total.get("spent_usd").and_then(Json::as_f64),
        Some(0.000002)
    );
    assert_eq!(
        total.get("pricing_available").and_then(Json::as_bool),
        Some(true)
    );
    let bot = bucket(spend, "bots", "default");
    assert_eq!(bot.get("spent_usd").and_then(Json::as_f64), Some(0.000002));
    let day_bucket = bucket(spend, "days", day);
    assert_eq!(
        day_bucket.get("spent_usd").and_then(Json::as_f64),
        Some(0.000002)
    );
    let other = spend
        .get("action_classes")
        .and_then(|classes| classes.get("other"))
        .expect("other class");
    assert_eq!(
        other.get("spent_usd").and_then(Json::as_f64),
        Some(0.000002),
        "a private tick lands in Other"
    );
    assert!(
        spend
            .get("runs")
            .and_then(Json::as_array)
            .expect("runs")
            .is_empty(),
        "a private run id must not appear in the spend route"
    );
    assert!(!spend.to_string().contains(run_id));
}

fn assert_no_content(harness: &Harness, spend: &Json) {
    for marker in ["PROMPT-SECRET", "ASSISTANT-SECRET"] {
        assert!(!spend.to_string().contains(marker), "route leaked {marker}");
    }
    let records = harness.open_store().records().expect("records");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].get("type").and_then(Json::as_str),
        Some("budget.tick")
    );
    assert!(
        records[0]
            .get("payload")
            .and_then(|p| p.get("prompt"))
            .is_none()
    );
    assert!(
        records[0]
            .get("payload")
            .and_then(|p| p.get("content"))
            .is_none()
    );
    let runs = harness.get_ok("/v1/runs");
    assert!(
        runs.as_array().expect("runs").is_empty(),
        "a private run appeared in /v1/runs"
    );
}

#[test]
fn scripted_private_run_cost_appears_in_spend_without_content_or_run_entry() {
    let harness = Harness::new("private-spend-route", APPROVAL_SCRIPT);
    let (status, run) =
        harness.create_private("PROMPT-SECRET spend route", "private-spend-key-0001");
    assert_eq!(status, 201, "{run}");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    let approval = harness.wait_for_pending(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    let cost = cost(2, 0.000001);
    record_private_cost(
        &harness.open_store(),
        &run_id,
        "default",
        "openrouter",
        1,
        &cost,
    )
    .expect("private cost");
    let records = harness.open_store().records().expect("records");
    let day = records[0]
        .get("occurred_at")
        .and_then(Json::as_str)
        .expect("occurred_at")[0..10]
        .to_string();
    let (status, decided) = harness.decide(approval_id, "private-spend-decision-0001");
    assert_eq!(status, 200, "{decided}");
    harness.wait_for_terminal(&run_id);
    let spend = harness.get_ok("/v1/spend");
    assert_route_has_cost_only(&spend, &run_id, &day);
    assert_no_content(&harness, &spend);
}
