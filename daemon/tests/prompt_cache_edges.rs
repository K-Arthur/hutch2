#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{Difficulty, ModelMetadata, ProviderKind, Router, RunRequest, Tier};
use hutch_daemon::store::{RunDetail, Store, stored_input_cost_usd};

use support::*;

fn cached_model(id: &str, mode: Option<&str>) -> ModelMetadata {
    let mut value = model(
        id,
        Tier::Cheap,
        100_000,
        0.0000001,
        0.000001,
        &[],
        &["none"],
    );
    if let Some(mode) = mode {
        value.caching.supported = true;
        value.caching.modes = vec![mode.to_string()];
    }
    value
}

fn simple_request(run_id: &str) -> RunRequest {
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

fn openai_server(cached: Option<u64>) -> MockServer {
    MockServer::start(Arc::new(move |request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(chat_body_optional_cache(
            "chat-1", model, None, "PONG", 100, 10, cached, None,
        ))
    }))
}

fn openai_router(dir: &TestDir, server: &MockServer, mode: Option<&str>) -> (Router, Arc<Store>) {
    let provider = provider_record(
        "openai",
        ProviderKind::OpenAi,
        &format!("{}/v1", server.url()),
        "env:OPENAI_TEST",
        vec![cached_model("gpt-cheap", mode)],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openai"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with("env:OPENAI_TEST", "open-secret"));
    (
        make_router(&dir.app_data(), Arc::clone(&store), credentials),
        store,
    )
}

fn assert_assembly_request(server: &MockServer) {
    for request in server.requests() {
        let body = request.json();
        if body.get("messages").is_none() {
            continue;
        }
        let messages = body
            .get("messages")
            .and_then(Json::as_array)
            .expect("messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(
            messages[0].get("role").and_then(Json::as_str),
            Some("system")
        );
        assert_eq!(messages[1].get("role").and_then(Json::as_str), Some("user"));
        assert!(!body.to_string().contains("cache_control"));
    }
}

#[test]
fn no_mechanism_with_missing_cache_field_is_unavailable() {
    let dir = TestDir::new("edge-missing");
    let server = openai_server(None);
    let (router, store) = openai_router(&dir, &server, None);
    let outcome = router
        .run_task(simple_request("run-1"))
        .expect("run")
        .to_json();
    assert_eq!(outcome.get("cached_input_tokens"), Some(&Json::Null));
    assert_eq!(
        outcome.get("cache_read_state").and_then(Json::as_str),
        Some("unavailable")
    );
    assert_eq!(
        outcome.get("cache_mechanism").and_then(Json::as_str),
        Some("none")
    );
    assert!(outcome.get("computed_usd").and_then(Json::as_f64).is_some());
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    let cache = cache_record(&detail);
    assert_eq!(cache.get("mechanism").and_then(Json::as_str), Some("none"));
    assert_eq!(
        cache.get("cache_read_state").and_then(Json::as_str),
        Some("unavailable")
    );
    assert_eq!(cache.get("cache_read_tokens"), Some(&Json::Null));
    assert_eq!(cache.get("unpriced_cache_tokens"), Some(&Json::Null));
    assert_eq!(
        cache
            .get("prefix_layers")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(3)
    );
    println!("no_mechanism_cache_record={cache}");
    assert_assembly_request(&server);
}

#[test]
fn no_mechanism_with_explicit_zero_is_measured_zero() {
    let dir = TestDir::new("edge-zero");
    let server = openai_server(Some(0));
    let (router, store) = openai_router(&dir, &server, None);
    let outcome = router
        .run_task(simple_request("run-1"))
        .expect("run")
        .to_json();
    assert_eq!(
        outcome.get("cached_input_tokens").and_then(Json::as_u64),
        Some(0)
    );
    assert_eq!(
        outcome.get("cache_read_state").and_then(Json::as_str),
        Some("measured")
    );
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    let cache = cache_record(&detail);
    assert_eq!(
        cache.get("cache_read_state").and_then(Json::as_str),
        Some("measured")
    );
    assert_eq!(
        cache.get("cache_read_tokens").and_then(Json::as_u64),
        Some(0)
    );
    assert_eq!(
        cache.get("unpriced_cache_tokens").and_then(Json::as_u64),
        Some(0)
    );
    assert_eq!(
        cache
            .get("prefix_layers")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(3)
    );
    assert_assembly_request(&server);
}

#[test]
fn mechanism_enabled_with_missing_cache_field_stays_unavailable() {
    let dir = TestDir::new("edge-implicit-missing");
    let server = openai_server(None);
    let (router, store) = openai_router(&dir, &server, Some("implicit"));
    let outcome = router
        .run_task(simple_request("run-1"))
        .expect("run")
        .to_json();
    assert_eq!(outcome.get("cached_input_tokens"), Some(&Json::Null));
    assert_eq!(
        outcome.get("cache_read_state").and_then(Json::as_str),
        Some("unavailable")
    );
    assert_eq!(
        outcome.get("cache_mechanism").and_then(Json::as_str),
        Some("implicit")
    );
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    let cache = cache_record(&detail);
    assert_eq!(
        cache.get("mechanism").and_then(Json::as_str),
        Some("implicit")
    );
    assert_eq!(
        cache.get("cache_read_state").and_then(Json::as_str),
        Some("unavailable")
    );
    assert_eq!(cache.get("cache_read_tokens"), Some(&Json::Null));
    assert_eq!(cache.get("unpriced_cache_tokens"), Some(&Json::Null));
    assert_eq!(
        cache.get("cache_rate_per_token").and_then(Json::as_f64),
        Some(0.00000005)
    );
    assert!(outcome.get("computed_usd").and_then(Json::as_f64).is_some());
    assert_assembly_request(&server);
}

fn no_rate_router(dir: &TestDir) -> (MockServer, Router, Arc<Store>) {
    let server = MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body_optional(
                "Relace", 0.00000002, 0.0000005, None,
            ));
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        MockResponse::json(chat_body(
            "gen-1",
            &model,
            Some("Relace"),
            "PONG",
            1000,
            10,
            400,
            None,
        ))
    }));
    let provider = openrouter_record(
        server.url(),
        vec![cached_model("vendor/cheap", Some("implicit"))],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let credentials = openrouter_credentials();
    (
        server,
        make_router(&dir.app_data(), Arc::clone(&store), credentials),
        store,
    )
}

fn assert_no_rate_records(outcome: &Json, cost: &Json, cache: &Json) {
    assert_eq!(outcome.get("computed_usd"), Some(&Json::Null));
    assert_eq!(
        outcome.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(cost.get("unit_prices"), Some(&Json::Null));
    assert_eq!(cost.get("computed_usd"), Some(&Json::Null));
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        cost.get("cached_input_tokens").and_then(Json::as_u64),
        Some(400)
    );
    assert_eq!(
        cost.get("unpriced_tokens").and_then(Json::as_u64),
        Some(1010)
    );
    assert!(stored_input_cost_usd(cost).is_none());
    assert_eq!(
        cache.get("cache_read_state").and_then(Json::as_str),
        Some("measured")
    );
    assert_eq!(
        cache.get("cache_read_tokens").and_then(Json::as_u64),
        Some(400)
    );
    assert_eq!(cache.get("cache_rate_per_token"), Some(&Json::Null));
    assert_eq!(
        cache.get("unpriced_cache_tokens").and_then(Json::as_u64),
        Some(400)
    );
    println!("no_cache_rate_cost_record={cost}");
    println!("no_cache_rate_measurement={cache}");
}

#[test]
fn cache_reads_without_endpoint_cache_rate_are_unpriced_not_full_or_zero() {
    let dir = TestDir::new("edge-no-rate");
    let (_server, router, store) = no_rate_router(&dir);
    let outcome = router
        .run_task(simple_request("run-1"))
        .expect("run")
        .to_json();
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    assert_no_rate_records(&outcome, cost_record(&detail), cache_record(&detail));
}
