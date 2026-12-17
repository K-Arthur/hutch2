use hutch_daemon::json::Json;
use hutch_daemon::policy::{GateOutcome, PolicyGate, bridge};
use hutch_daemon::store::RollupSet;

use crate::fixtures::{
    ALPHA_RUN, BETA_RUN, DIGEST_ARM_AT, DIGEST_AT, PRIVATE_RUN, assert_bucket_near, seed,
    write_digest_schedule,
};
use crate::harness::Harness;

fn bucket<'a>(value: &'a Json, key: &str, scope_id: &str) -> &'a Json {
    value
        .get(key)
        .and_then(Json::as_array)
        .expect(key)
        .iter()
        .find(|item| item.get("scope_id").and_then(Json::as_str) == Some(scope_id))
        .unwrap_or_else(|| panic!("missing {key} bucket {scope_id}"))
}

fn assert_known_bucket(view: &Json) {
    let total = view.get("totals").expect("totals");
    assert_eq!(total.get("spent_usd"), Some(&Json::Null));
    assert_eq!(total.get("amount_usd"), Some(&Json::Null));
    assert_eq!(
        total.get("known_subtotal_usd").and_then(Json::as_f64),
        Some(0.000000005)
    );
    assert_eq!(
        total.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(total.get("known").and_then(Json::as_bool), Some(false));
    assert_eq!(total.get("cost_records").and_then(Json::as_u64), Some(3));
    assert_eq!(
        total.get("unpriced_records").and_then(Json::as_u64),
        Some(1)
    );
    assert_eq!(total.get("priced_tokens").and_then(Json::as_u64), Some(5));
    assert_eq!(
        total.get("unpriced_tokens").and_then(Json::as_u64),
        Some(10)
    );
    assert_known_days(view);
}

fn assert_known_days(view: &Json) {
    let day_11 = bucket(view, "days", "2026-12-11");
    assert_bucket_near(day_11, "spent_usd", 0.000000005);
    assert_bucket_near(day_11, "known_subtotal_usd", 0.000000005);
    assert_eq!(day_11.get("cost_records").and_then(Json::as_u64), Some(2));
    let day_12 = bucket(view, "days", "2026-12-12");
    assert_eq!(day_12.get("spent_usd"), Some(&Json::Null));
    assert_bucket_near(day_12, "known_subtotal_usd", 0.0);
    assert_eq!(
        day_12.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        day_12.get("unpriced_records").and_then(Json::as_u64),
        Some(1)
    );
    assert_eq!(
        day_12.get("unpriced_tokens").and_then(Json::as_u64),
        Some(10)
    );
}

fn assert_botas_and_classes(view: &Json) {
    let alpha = bucket(view, "bots", "alpha");
    assert_bucket_near(alpha, "spent_usd", 0.000000005);
    let beta = bucket(view, "bots", "beta");
    assert_eq!(beta.get("spent_usd"), Some(&Json::Null));
    assert_eq!(
        beta.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    let classes = view.get("action_classes").expect("action_classes");
    let write = classes.get("write").expect("write class");
    assert_bucket_near(write, "spent_usd", 0.000000003);
    let other = classes.get("other").expect("other class");
    assert_eq!(other.get("spent_usd"), Some(&Json::Null));
    assert_bucket_near(other, "known_subtotal_usd", 0.000000002);
    assert_eq!(other.get("cost_records").and_then(Json::as_u64), Some(2));
}

fn assert_matches_store(view: &Json, rollups: &RollupSet) {
    for scope in ["days", "bots"] {
        let expected = if scope == "days" {
            &rollups.days
        } else {
            &rollups.bots
        };
        for rollup in expected {
            let item = bucket(view, scope, &rollup.scope_id);
            assert_eq!(
                item.get("pricing_available").and_then(Json::as_bool),
                Some(rollup.total.pricing_available()),
                "{scope} {} pricing_available",
                rollup.scope_id
            );
            assert_eq!(
                item.get("spent_usd").and_then(Json::as_f64),
                rollup.total.spent_usd()
            );
            assert_eq!(
                item.get("priced_tokens").and_then(Json::as_u64),
                Some(rollup.total.priced_tokens)
            );
            assert_eq!(
                item.get("unpriced_tokens").and_then(Json::as_u64),
                Some(rollup.total.unpriced_tokens)
            );
        }
    }
}

fn assert_matches_digest(view: &Json, digest: &Json) {
    let spend = digest.get("spend").expect("digest spend");
    assert_eq!(spend.get("known").and_then(Json::as_bool), Some(false));
    assert_eq!(spend.get("amount_usd"), Some(&Json::Null));
    assert_eq!(
        spend.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_route_runs_match_digest(view, spend);
}

fn assert_route_runs_match_digest(view: &Json, spend: &Json) {
    let runs = view
        .get("runs")
        .and_then(Json::as_array)
        .expect("route runs");
    assert_eq!(runs.len(), 2);
    assert!(
        runs.iter()
            .any(|item| item.get("scope_id").and_then(Json::as_str) == Some(ALPHA_RUN))
    );
    assert!(
        runs.iter()
            .any(|item| item.get("scope_id").and_then(Json::as_str) == Some(BETA_RUN))
    );
    let priced: u64 = runs
        .iter()
        .filter_map(|item| item.get("priced_tokens").and_then(Json::as_u64))
        .sum();
    let unpriced: u64 = runs
        .iter()
        .filter_map(|item| item.get("unpriced_tokens").and_then(Json::as_u64))
        .sum();
    assert_eq!(
        Some(priced),
        spend.get("priced_tokens").and_then(Json::as_u64)
    );
    assert_eq!(
        Some(unpriced),
        spend.get("unpriced_tokens").and_then(Json::as_u64)
    );
    let unknown = spend
        .get("unknown_runs")
        .and_then(Json::as_array)
        .expect("unknown_runs");
    assert!(unknown.iter().any(|item| item.as_str() == Some(BETA_RUN)));
    assert!(
        !unknown
            .iter()
            .any(|item| item.as_str() == Some(PRIVATE_RUN))
    );
}

fn assert_caps_deny_with_private_day(harness: &Harness) {
    let policy_path = harness.app_data().join("policy/policy.json");
    let text = std::fs::read_to_string(&policy_path).expect("policy");
    let capped = text.replace("\"caps\": {}", "\"caps\": {\"per_day_usd\": 0.0000000045}");
    assert_ne!(capped, text, "policy caps fixture did not change");
    std::fs::write(&policy_path, capped).expect("policy write");
    let store = harness.open_store();
    let gate = PolicyGate::open(harness.app_data(), store).expect("gate");
    let parsed = bridge::parse_permission(&permission()).expect("permission");
    let outcome = gate
        .evaluate(&parsed, ALPHA_RUN, "2026-12-11T23:50:00Z")
        .expect("evaluate");
    let GateOutcome::Immediate(decision) = outcome else {
        panic!("day cap over private-inclusive spend must deny immediately");
    };
    assert_eq!(decision.reason_code.as_str(), "denied_cap_exceeded");
}

fn permission() -> Json {
    Json::object(vec![
        ("sessionId", Json::string("session-run-alpha")),
        (
            "options",
            Json::Array(vec![Json::object(vec![
                ("kind", Json::string("allow_once")),
                ("optionId", Json::string("allow-once")),
            ])]),
        ),
        (
            "toolCall",
            Json::object(vec![
                ("toolCallId", Json::string("approval-seeded-1")),
                (
                    "rawInput",
                    Json::object(vec![("tool", Json::string("write_file"))]),
                ),
                (
                    "content",
                    Json::Array(vec![Json::object(vec![(
                        "content",
                        Json::object(vec![("text", Json::string("path: notes.txt"))]),
                    )])]),
                ),
            ]),
        ),
    ])
}

#[test]
fn seeded_ticks_agree_with_store_digest_and_survive_restart() {
    let mut harness = Harness::new("spend-route-seeded");
    seed(&harness);
    write_digest_schedule(&harness);
    harness.tick(DIGEST_ARM_AT);
    harness.tick(DIGEST_AT);
    let view = harness.get_ok("/v1/spend");
    assert_known_bucket(&view);
    assert_botas_and_classes(&view);
    let records = harness.open_store().records().expect("records");
    let rollups = hutch_daemon::store::rollups(&records);
    assert_matches_store(&view, &rollups);
    let digest = harness.get_ok("/v1/digest");
    assert_matches_digest(&view, &digest);
    let text = view.to_string();
    assert!(!text.contains(PRIVATE_RUN));
    assert!(!text.contains("private-secret"));
    let runs = harness.get_ok("/v1/runs");
    assert!(!runs.to_string().contains(PRIVATE_RUN));
    assert_eq!(runs.as_array().map(<[Json]>::len), Some(2));
    harness.restart();
    let after = harness.get_ok("/v1/spend");
    assert_eq!(view, after, "rollup changed across restart");
    assert_caps_deny_with_private_day(&harness);
}
