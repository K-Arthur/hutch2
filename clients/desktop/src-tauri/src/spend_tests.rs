use serde_json::{Value, json};

use super::{aggregate_details, derive_provider};

fn tick(
    run_id: &str,
    store_seq: u64,
    occurred_at: &str,
    computed: Option<f64>,
    unpriced_tokens: u64,
    endpoint: Option<&str>,
    provider: &str,
) -> Value {
    let priced = computed.is_some();
    json!({
        "store_seq": store_seq,
        "run_id": run_id,
        "type": "budget.tick",
        "occurred_at": occurred_at,
        "payload": {
            "cost": {
                "computed_usd": computed,
                "priced_tokens": if priced { 100 } else { 0 },
                "unpriced_tokens": unpriced_tokens,
                "pricing_available": priced,
                "serving_endpoint": endpoint,
                "provider": provider,
                "reconciliation": "unavailable",
            }
        }
    })
}

fn started(run_id: &str, store_seq: u64, bot: &str) -> Value {
    json!({
        "store_seq": store_seq,
        "run_id": run_id,
        "type": "run.started",
        "occurred_at": "2026-12-11T00:00:00Z",
        "payload": {"bot_id": bot}
    })
}

fn detail(run_id: &str, prompt: &str, events: Vec<Value>) -> Value {
    json!({
        "run": {
            "id": run_id,
            "prompt": prompt,
            "model": "model",
            "provider": "openrouter.default",
            "state": "completed",
            "created_at": "2026-12-11T00:00:00Z",
            "ended_at": "2026-12-11T00:00:02Z"
        },
        "events": events,
        "unmapped": [],
        "tool_calls": []
    })
}

fn group<'a>(list: &'a Value, scope_id: &str) -> &'a Value {
    list.as_array()
        .expect("array")
        .iter()
        .find(|item| item.get("scope_id").and_then(Value::as_str) == Some(scope_id))
        .unwrap_or_else(|| panic!("missing group {scope_id}"))
}

#[test]
fn priced_ticks_roll_up_by_run_day_bot_and_provider() {
    let view = aggregate_details(&priced_details());
    assert_eq!(view.get("available").and_then(Value::as_bool), Some(true));
    assert_eq!(
        group(view.get("runs").unwrap(), "run-a")
            .get("spent_usd")
            .and_then(Value::as_f64),
        Some(0.000000012)
    );
    assert_eq!(
        group(view.get("runs").unwrap(), "run-a")
            .get("cost_records")
            .and_then(Value::as_u64),
        Some(2)
    );
    assert_eq!(
        group(view.get("days").unwrap(), "2026-12-11")
            .get("priced_tokens")
            .and_then(Value::as_u64),
        Some(200)
    );
    assert_eq!(
        group(view.get("bots").unwrap(), "alpha")
            .get("spent_usd")
            .and_then(Value::as_f64),
        Some(0.000000012)
    );
    let sail = group(view.get("providers").unwrap(), "Sail Research");
    assert_eq!(
        sail.get("provider_fields")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    let host = group(view.get("providers").unwrap(), "openrouter.ai");
    assert_eq!(
        host.get("spent_usd").and_then(Value::as_f64),
        Some(0.000000003)
    );
    assert_eq!(
        view.get("totals")
            .and_then(|t| t.get("spent_usd"))
            .and_then(Value::as_f64),
        Some(0.000000015)
    );
}

fn priced_details() -> Vec<Value> {
    vec![
        detail(
            "run-a",
            "first",
            vec![
                started("run-a", 1, "alpha"),
                tick(
                    "run-a",
                    2,
                    "2026-12-11T00:00:01Z",
                    Some(0.000000006),
                    0,
                    Some("Sail Research"),
                    "openrouter.default",
                ),
                tick(
                    "run-a",
                    3,
                    "2026-12-11T00:00:02Z",
                    Some(0.000000006),
                    0,
                    Some("Sail Research"),
                    "openrouter.default",
                ),
            ],
        ),
        detail(
            "run-b",
            "second",
            vec![
                started("run-b", 4, "beta"),
                tick(
                    "run-b",
                    5,
                    "2026-12-12T00:00:01Z",
                    Some(0.000000003),
                    0,
                    Some("https://OpenRouter.ai/api/v1"),
                    "openrouter.alt",
                ),
            ],
        ),
    ]
}

#[test]
fn an_unpriced_tick_makes_total_unknown_with_count() {
    let details = vec![detail(
        "run-a",
        "mixed",
        vec![
            started("run-a", 1, "alpha"),
            tick(
                "run-a",
                2,
                "2026-12-11T00:00:01Z",
                Some(0.000000003),
                0,
                Some("endpoint"),
                "p",
            ),
            tick(
                "run-a",
                3,
                "2026-12-11T00:00:02Z",
                None,
                40,
                Some("endpoint"),
                "p",
            ),
        ],
    )];
    let view = aggregate_details(&details);
    let run = group(view.get("runs").unwrap(), "run-a");
    assert_eq!(run.get("spent_usd"), Some(&Value::Null));
    assert_eq!(
        run.get("pricing_available").and_then(Value::as_bool),
        Some(false)
    );
    assert_eq!(run.get("unpriced_records").and_then(Value::as_u64), Some(1));
    assert_eq!(run.get("unpriced_tokens").and_then(Value::as_u64), Some(40));
    assert_eq!(
        view.get("totals").and_then(|t| t.get("spent_usd")),
        Some(&Value::Null)
    );
    assert_eq!(
        view.get("totals")
            .and_then(|t| t.get("unpriced_records"))
            .and_then(Value::as_u64),
        Some(1)
    );
}

#[test]
fn empty_store_has_no_invented_groups_or_zero_cost() {
    let view = aggregate_details(&[]);
    assert_eq!(
        view.get("runs").and_then(Value::as_array).map(Vec::len),
        Some(0)
    );
    assert_eq!(
        view.get("days").and_then(Value::as_array).map(Vec::len),
        Some(0)
    );
    let totals = view.get("totals").unwrap();
    assert_eq!(totals.get("cost_records").and_then(Value::as_u64), Some(0));
    assert_eq!(totals.get("spent_usd"), Some(&Value::Null));
    let other = view
        .get("action_classes")
        .and_then(|classes| classes.get("other"))
        .unwrap();
    assert_eq!(other.get("cost_records").and_then(Value::as_u64), Some(0));
}

#[test]
fn action_class_attribution_follows_the_latest_approval_request() {
    let details = vec![detail(
        "run-a",
        "class",
        vec![
            started("run-a", 1, "alpha"),
            json!({
                "store_seq": 2,
                "run_id": "run-a",
                "type": "approval.requested",
                "occurred_at": "2026-12-11T00:00:01Z",
                "payload": {"action": {"class": "delete", "tool": "shell"}}
            }),
            tick(
                "run-a",
                3,
                "2026-12-11T00:00:02Z",
                Some(0.000000001),
                0,
                Some("endpoint"),
                "p",
            ),
        ],
    )];
    let view = aggregate_details(&details);
    let classes = view.get("action_classes").unwrap();
    assert_eq!(
        classes
            .get("delete")
            .unwrap()
            .get("spent_usd")
            .and_then(Value::as_f64),
        Some(0.000000001)
    );
    assert_eq!(
        classes
            .get("other")
            .unwrap()
            .get("cost_records")
            .and_then(Value::as_u64),
        Some(0)
    );
}

#[test]
fn provider_derivation_uses_endpoint_then_provider_field() {
    let url = json!({"serving_endpoint": "https://api.example.ai/v1", "provider": "p"});
    assert_eq!(derive_provider(&url), "api.example.ai");
    let label = json!({"serving_endpoint": "Sail Research", "provider": "openrouter.default"});
    assert_eq!(derive_provider(&label), "Sail Research");
    let fallback = json!({"serving_endpoint": null, "provider": "openrouter.default"});
    assert_eq!(derive_provider(&fallback), "openrouter.default");
    let unknown = json!({"serving_endpoint": null, "provider": ""});
    assert_eq!(derive_provider(&unknown), "unknown");
}
