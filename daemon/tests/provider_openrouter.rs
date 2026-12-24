#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{BotChoice, CapabilityNeeds, Difficulty, Router, RunRequest, Tier};
use hutch_daemon::store::Store;

use support::*;

fn routed_provider(server: &MockServer) -> hutch_daemon::provider::ProviderRecord {
    let mut cheap = model(
        "vendor/cheap",
        Tier::Cheap,
        123_456,
        0.0000001,
        0.000001,
        &["tools", "structured_outputs", "temperature"],
        &["openrouter_tools"],
    );
    cheap.pricing.cache_read_per_token = Some(0.00000005);
    let limited = model(
        "vendor/limited",
        Tier::Balanced,
        10_000,
        0.0000001,
        0.000001,
        &[],
        &["none"],
    );
    let ghost = model(
        "vendor/ghost",
        Tier::Balanced,
        10_000,
        0.0000001,
        0.000001,
        &[],
        &["none"],
    );
    let mut provider = openrouter_record(server.url(), vec![cheap, limited, ghost]);
    provider.routing.order = vec!["Relace".to_string()];
    provider.routing.only = vec!["Relace".to_string()];
    provider.routing.ignore = vec!["Bad".to_string()];
    provider.routing.sort = "latency".to_string();
    provider.routing.max_price.prompt = Some(3.0);
    provider.routing.max_price.completion = Some(4.0);
    provider.routing.max_price.request = Some(2.0);
    provider.routing.allow_fallbacks = false;
    provider
}

fn configured_provider(dir: &TestDir) -> (MockServer, Router, Arc<Store>) {
    let server = openrouter_server("Relace");
    let provider = routed_provider(&server);
    let mut bots = BTreeMap::new();
    for bot in ["limited", "ghost"] {
        bots.insert(
            bot.to_string(),
            BotChoice {
                sticky: true,
                provider: Some("openrouter".to_string()),
                model: Some(format!("vendor/{bot}")),
                variant: None,
                zdr: None,
                persistent: false,
            },
        );
    }
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), bots),
    );
    let store = open_store(&dir.app_data());
    let router = make_router(
        &dir.app_data(),
        Arc::clone(&store),
        openrouter_credentials(),
    );
    (server, router, store)
}

fn trivial_request() -> RunRequest {
    let mut request = RunRequest::new("ping");
    request.difficulty = Difficulty::Trivial;
    request
}

#[test]
fn capability_check_fails_closed_without_http() {
    let dir = TestDir::new("capability");
    let (server, router, _store) = configured_provider(&dir);
    let mut limited = trivial_request();
    limited.bot_id = "limited".to_string();
    limited.needs = CapabilityNeeds {
        structured_outputs: true,
        ..CapabilityNeeds::default()
    };
    assert!(router.route(&limited).is_err());
    let mut too_small = trivial_request();
    too_small.needs.min_context = Some(999_999);
    assert!(router.route(&too_small).is_err());
    assert!(server.requests().is_empty());
}

#[test]
fn variants_are_shorthand_and_free_is_not_user_visible() {
    let dir = TestDir::new("variants");
    let (_server, router, _store) = configured_provider(&dir);
    for (variant, expected_sort) in [(":floor", "price"), (":nitro", "throughput")] {
        let mut request = trivial_request();
        request.variant = Some(variant.to_string());
        let decision = router.route(&request).expect("variant route");
        assert_eq!(decision.routing.sort, expected_sort);
        assert_eq!(decision.variant.as_deref(), Some(variant));
    }
    let mut exacto = trivial_request();
    exacto.variant = Some(":exacto".to_string());
    assert_eq!(
        router.route(&exacto).expect("exacto").variant.as_deref(),
        Some(":exacto")
    );
    let mut free = trivial_request();
    free.variant = Some(":free".to_string());
    assert!(router.route(&free).is_err());
    free.user_visible = false;
    assert_eq!(
        router
            .route(&free)
            .expect("background free")
            .variant
            .as_deref(),
        Some(":free")
    );
}

fn routing_run(dir: &TestDir) -> (Json, Json, Arc<Store>) {
    let (server, router, store) = configured_provider(dir);
    let mut request = trivial_request();
    request.variant = Some(":nitro".to_string());
    request.zdr = true;
    request.reasoning_effort = Some("none".to_string());
    let outcome = router.run_task(request).expect("run").to_json();
    let chat = server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat request");
    (outcome, chat.json(), store)
}

fn assert_provider_object(provider: &Json) {
    for key in ["order", "only", "ignore"] {
        assert_eq!(
            provider
                .get(key)
                .and_then(Json::as_array)
                .map(<[Json]>::len),
            Some(1)
        );
    }
    assert_eq!(
        provider.get("sort").and_then(Json::as_str),
        Some("throughput")
    );
    assert_eq!(
        provider.get("data_collection").and_then(Json::as_str),
        Some("deny")
    );
    assert_eq!(
        provider.get("require_parameters").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        provider.get("allow_fallbacks").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(provider.get("zdr").and_then(Json::as_bool), Some(true));
    let cap = provider
        .get("max_price")
        .and_then(|price| price.get("request"))
        .and_then(Json::as_f64)
        .expect("request cap");
    assert!(cap <= 0.5, "{cap}");
}

fn assert_zdr_decision(store: &Store, outcome: &Json) {
    let detail = store.run(&run_id(outcome)).expect("detail").expect("run");
    let decision_record = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("routing.decision"))
        .expect("routing record");
    let raw = decision_record.get("payload").expect("payload");
    assert_eq!(
        raw.get("zdr_scope").and_then(Json::as_str),
        Some("inference_routing_only")
    );
    assert_eq!(
        raw.get("zdr_excludes")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(2)
    );
    assert!(
        raw.get("zdr_note")
            .and_then(Json::as_str)
            .unwrap()
            .contains("plugins")
    );
}

#[test]
fn openrouter_request_uses_capped_routing_object_and_zdr() {
    let dir = TestDir::new("routing-object");
    let (outcome, body, store) = routing_run(&dir);
    assert_eq!(field(&outcome, &["variant"]).as_str(), Some(":nitro"));
    assert_eq!(
        body.get("model").and_then(Json::as_str),
        Some("vendor/cheap:nitro")
    );
    assert!(body.get("zdr").is_none());
    assert_eq!(
        body.get("reasoning")
            .and_then(|value| value.get("effort"))
            .and_then(Json::as_str),
        Some("none")
    );
    assert_provider_object(body.get("provider").expect("provider object"));
    assert_zdr_decision(&store, &outcome);
}

#[test]
fn openrouter_cost_uses_live_endpoint_price_not_model_level() {
    let dir = TestDir::new("endpoint-cost");
    let (_server, router, store) = configured_provider(&dir);
    let outcome = router.run_task(trivial_request()).expect("run").to_json();
    assert_eq!(
        field(&outcome, &["pricing_available"]).as_bool(),
        Some(true)
    );
    let computed = field(&outcome, &["computed_usd"])
        .as_f64()
        .expect("computed");
    assert!((computed - 0.000007).abs() < 1e-12, "{computed}");
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    let tick = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .expect("tick");
    let cost = tick
        .get("payload")
        .and_then(|p| p.get("cost"))
        .expect("cost");
    assert_eq!(
        cost.get("generation_id").and_then(Json::as_str),
        Some("gen-1")
    );
    assert_eq!(
        cost.get("serving_endpoint").and_then(Json::as_str),
        Some("Relace")
    );
    assert_eq!(
        cost.get("reconciliation").and_then(Json::as_str),
        Some("matched")
    );
    assert_eq!(
        cost.get("unit_prices")
            .and_then(|p| p.get("prompt"))
            .and_then(Json::as_f64),
        Some(0.00000002)
    );
    assert_eq!(
        cost.get("unit_prices")
            .and_then(|p| p.get("completion"))
            .and_then(Json::as_f64),
        Some(0.0000005)
    );
}

#[test]
fn unknown_endpoint_price_is_unknown_never_zero() {
    let dir = TestDir::new("ghost");
    let (_server, router, store) = configured_provider(&dir);
    let mut request = trivial_request();
    request.bot_id = "ghost".to_string();
    let outcome = router.run_task(request).expect("ghost run").to_json();
    assert_eq!(
        field(&outcome, &["pricing_available"]).as_bool(),
        Some(false)
    );
    assert_eq!(field(&outcome, &["computed_usd"]), &Json::Null);
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    let tick = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .expect("tick");
    let cost = tick
        .get("payload")
        .and_then(|p| p.get("cost"))
        .expect("cost");
    assert_eq!(cost.get("computed_usd"), Some(&Json::Null));
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        cost.get("unpriced_tokens").and_then(Json::as_u64),
        Some(110)
    );
    assert_eq!(cost.get("unit_prices"), Some(&Json::Null));
}
