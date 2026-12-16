use serde_json::{Value, json};

use super::from_route;

fn bucket(scope: &str, scope_id: &str) -> Value {
    json!({
        "scope": scope,
        "scope_id": scope_id,
        "limit_usd": null,
        "spent_usd": 0.000000001,
        "amount_usd": 0.000000001,
        "known_subtotal_usd": 0.000000001,
        "remaining_usd": null,
        "known": true,
        "pricing_available": true,
        "basis": "hutch_computed",
        "priced_tokens": 3,
        "unpriced_tokens": 0,
        "cost_records": 1,
        "unpriced_records": 0
    })
}

fn route() -> Value {
    let mut classes = serde_json::Map::new();
    classes.insert("other".to_string(), bucket("action_class", "other"));
    let mut provider = bucket("provider", "Sail Research");
    provider
        .as_object_mut()
        .unwrap()
        .insert("provider_fields".to_string(), json!(["openrouter"]));
    json!({
        "available": true,
        "source": "transcript_store",
        "provider_grouping": "serving_endpoint host or endpoint label",
        "totals": {
            "scope": "total",
            "scope_id": "all",
            "spent_usd": null,
            "amount_usd": null,
            "known_subtotal_usd": 0.000000005,
            "known": false,
            "pricing_available": false,
            "basis": "unknown",
            "priced_tokens": 5,
            "unpriced_tokens": 10,
            "cost_records": 3,
            "unpriced_records": 1
        },
        "runs": [bucket("run", "run-alpha")],
        "days": [bucket("day", "2026-12-11")],
        "bots": [bucket("bot", "alpha")],
        "providers": [provider],
        "action_classes": Value::Object(classes)
    })
}

#[test]
fn route_figures_pass_through_unchanged_with_private_and_unknown_fields() {
    let input = route();
    let view = from_route(input.clone()).expect("route accepted");
    assert_eq!(view, input);
    assert_eq!(
        view.get("totals").unwrap().get("spent_usd"),
        Some(&Value::Null)
    );
    assert_eq!(
        view.get("totals")
            .unwrap()
            .get("known_subtotal_usd")
            .and_then(Value::as_f64),
        Some(0.000000005)
    );
    let runs = view.get("runs").and_then(Value::as_array).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].get("scope_id").and_then(Value::as_str),
        Some("run-alpha")
    );
}

#[test]
fn missing_groups_and_bad_shapes_are_rejected() {
    for key in [
        "totals",
        "runs",
        "days",
        "bots",
        "providers",
        "action_classes",
    ] {
        let mut incomplete = route();
        incomplete.as_object_mut().unwrap().remove(key);
        assert!(
            from_route(incomplete).is_err(),
            "missing {key} was accepted"
        );
    }
    let mut bad_shape = route();
    bad_shape
        .as_object_mut()
        .unwrap()
        .insert("runs".to_string(), json!({}));
    assert!(from_route(bad_shape).is_err(), "object runs were accepted");
}

#[test]
fn non_object_and_unavailable_responses_are_rejected() {
    assert!(from_route(json!(["not", "an", "object"])).is_err());
    let mut unavailable = route();
    unavailable
        .as_object_mut()
        .unwrap()
        .insert("available".to_string(), json!(false));
    assert!(from_route(unavailable).is_err());
}
