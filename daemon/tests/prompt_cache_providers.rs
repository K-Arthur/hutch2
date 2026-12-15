#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{
    Difficulty, Fallback, ModelMetadata, ProviderKind, Router, RunRequest, Tier,
};
use hutch_daemon::store::{RunDetail, Store, stored_input_cost_usd};

use support::*;

fn cached_model(id: &str, mode: Option<&str>) -> ModelMetadata {
    let mut value = model(id, Tier::Cheap, 100_000, 0.000001, 0.000002, &[], &["none"]);
    if let Some(mode) = mode {
        value.caching.supported = true;
        value.caching.modes = vec![mode.to_string()];
    }
    value
}

fn layered_request(run_id: &str) -> RunRequest {
    let mut request = RunRequest::new("Summarise the note.");
    request.difficulty = Difficulty::Trivial;
    request.system = "SYS".to_string();
    request.memory = "MEM".to_string();
    request.skills = "SKL".to_string();
    request.volatile_context = vec![format!("run_id={run_id}")];
    request
}

fn cost_record(detail: &RunDetail) -> &Json {
    detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .and_then(|event| event.get("payload"))
        .and_then(|payload| payload.get("cost"))
        .expect("cost record")
}

fn cache_record(detail: &RunDetail) -> &Json {
    detail
        .unmapped
        .iter()
        .find(|record| {
            record.get("reason").and_then(Json::as_str) == Some("prompt cache measurement")
        })
        .and_then(|record| record.get("raw"))
        .expect("cache measurement record")
}

fn anthropic_router(dir: &TestDir, server: &MockServer) -> (Router, Arc<Store>) {
    let mut anthropic = cached_model("claude-cheap", Some("explicit"));
    anthropic.pricing.cache_read_per_token = Some(0.0000005);
    let provider = provider_record(
        "anthropic",
        ProviderKind::Anthropic,
        &format!("{}/v1", server.url()),
        "env:ANTHROPIC_TEST",
        vec![anthropic],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["anthropic"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with("env:ANTHROPIC_TEST", "anth-secret"));
    (
        make_router(&dir.app_data(), Arc::clone(&store), credentials),
        store,
    )
}

fn assert_anthropic_records(outcome: &Json, cost: &Json, cache: &Json) {
    assert_eq!(
        outcome.get("cached_input_tokens").and_then(Json::as_u64),
        Some(1500)
    );
    assert_eq!(
        outcome.get("input_tokens").and_then(Json::as_u64),
        Some(1700)
    );
    assert_eq!(
        outcome.get("cache_read_state").and_then(Json::as_str),
        Some("measured")
    );
    assert_eq!(
        outcome.get("cache_mechanism").and_then(Json::as_str),
        Some("explicit")
    );
    assert_eq!(cost.get("input_tokens").and_then(Json::as_u64), Some(1700));
    assert_eq!(
        cost.get("cached_input_tokens").and_then(Json::as_u64),
        Some(1500)
    );
    let input_cost = stored_input_cost_usd(cost).expect("input cost");
    assert!((input_cost - 0.00095).abs() < 1e-12, "{input_cost}");
    let total = cost
        .get("computed_usd")
        .and_then(Json::as_f64)
        .expect("total");
    assert!((total - 0.00097).abs() < 1e-12, "{total}");
    assert_eq!(
        cache.get("cache_read_tokens").and_then(Json::as_u64),
        Some(1500)
    );
    assert_eq!(
        cache.get("cache_read_field").and_then(Json::as_str),
        Some("usage.cache_read_input_tokens")
    );
    assert_eq!(
        cache.get("cache_rate_per_token").and_then(Json::as_f64),
        Some(0.0000005)
    );
    assert_eq!(
        cache.get("unpriced_cache_tokens").and_then(Json::as_u64),
        Some(0)
    );
}

#[test]
fn explicit_anthropic_cache_reads_are_priced_at_model_cache_rate() {
    let dir = TestDir::new("anthropic-price");
    let server = MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(anthropic_body_with_cache(
            "msg-1",
            model,
            "PONG",
            200,
            10,
            Some(1500),
        ))
    }));
    let (router, store) = anthropic_router(&dir, &server);
    let outcome = router
        .run_task(layered_request("run-1"))
        .expect("run")
        .to_json();
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    assert_anthropic_records(&outcome, cost_record(&detail), cache_record(&detail));
    let body = server.requests()[0].json();
    let system = body
        .get("system")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .expect("system block");
    assert_eq!(
        system
            .get("cache_control")
            .and_then(|value| value.get("type"))
            .and_then(Json::as_str),
        Some("ephemeral")
    );
}

fn fallback_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body(
                "Relace",
                0.00000002,
                0.0000005,
                0.000000015,
            ));
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        if model == "vendor/primary" {
            return MockResponse::status(429, error_body("rate limited"));
        }
        MockResponse::json(chat_body(
            "gen-fb",
            &model,
            Some("Relace"),
            "FALLBACK",
            100,
            5,
            0,
            None,
        ))
    }))
}

fn fallback_provider(url: &str) -> hutch_daemon::provider::ProviderRecord {
    let mut primary = cached_model("vendor/primary", Some("implicit"));
    primary.pricing.cache_read_per_token = Some(0.00000001);
    let mut fallback = cached_model("vendor/fallback", None);
    fallback.pricing.cache_read_per_token = Some(0.00000001);
    let mut provider = openrouter_record(url, vec![primary, fallback]);
    provider.fallbacks = vec![Fallback {
        bot_id: "default".to_string(),
        models: vec!["vendor/primary".to_string(), "vendor/fallback".to_string()],
        triggers: vec!["rate_limit".to_string()],
        visible_in_transcript: true,
    }];
    provider
}

#[test]
fn fallback_records_cache_and_cost_for_serving_model() {
    let dir = TestDir::new("edge-fallback");
    let server = fallback_server();
    let provider = fallback_provider(server.url());
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let router = make_router(
        &dir.app_data(),
        Arc::clone(&store),
        openrouter_credentials(),
    );
    let outcome = router
        .run_task(layered_request("run-1"))
        .expect("fallback")
        .to_json();
    assert_eq!(
        outcome.get("fallback_used").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        outcome.get("served_model").and_then(Json::as_str),
        Some("vendor/fallback")
    );
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    let cost = cost_record(&detail);
    let cache = cache_record(&detail);
    assert_eq!(
        cost.get("model").and_then(Json::as_str),
        Some("vendor/fallback")
    );
    assert_eq!(
        cache.get("model").and_then(Json::as_str),
        Some("vendor/fallback")
    );
    assert_eq!(cache.get("mechanism").and_then(Json::as_str), Some("none"));
    assert_eq!(
        cache.get("cache_read_state").and_then(Json::as_str),
        Some("measured")
    );
    assert_eq!(
        cache.get("cache_read_tokens").and_then(Json::as_u64),
        Some(0)
    );
}
