#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{Fallback, Router, Tier};
use hutch_daemon::store::Store;

use support::*;

fn fallback_server() -> MockServer {
    MockServer::start(Arc::new(|req| {
        if req.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body(
                "Relace",
                0.00000002,
                0.0000005,
                0.000000015,
            ));
        }
        let body = req.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        if model == "vendor/primary" {
            return MockResponse::status(429, error_body("rate limited"));
        }
        MockResponse::json(chat_body(
            "gen-fb",
            model,
            Some("Relace"),
            "FALLBACK",
            100,
            5,
            0,
            Some(0.0000045),
        ))
    }))
}

fn fallback_provider(url: &str) -> hutch_daemon::provider::ProviderRecord {
    let mut provider = openrouter_record(
        url,
        vec![
            model(
                "vendor/primary",
                Tier::Cheap,
                100_000,
                0.00000002,
                0.0000005,
                &[],
                &["none"],
            ),
            model(
                "vendor/fallback",
                Tier::Cheap,
                100_000,
                0.00000002,
                0.0000005,
                &[],
                &["none"],
            ),
        ],
    );
    provider.fallbacks = vec![Fallback {
        bot_id: "default".to_string(),
        models: vec!["vendor/primary".to_string(), "vendor/fallback".to_string()],
        triggers: vec![
            "outage".to_string(),
            "rate_limit".to_string(),
            "context_error".to_string(),
        ],
        visible_in_transcript: true,
    }];
    provider
}

fn fallback_case(name: &str) -> (TestDir, MockServer, Router, Arc<Store>, Json) {
    let dir = TestDir::new(name);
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
    let outcome = run_trivial(&router, "please answer");
    (dir, server, router, store, outcome)
}

#[test]
fn forced_fallback_lands_on_next_model() {
    let (_dir, server, _router, _store, outcome) = fallback_case("fallback-land");
    assert_eq!(field(&outcome, &["fallback_used"]).as_bool(), Some(true));
    assert_eq!(field(&outcome, &["fallback_index"]).as_u64(), Some(1));
    assert_eq!(
        field(&outcome, &["served_model"]).as_str(),
        Some("vendor/fallback")
    );
    let chats: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .collect();
    assert_eq!(chats.len(), 2);
    assert_eq!(
        chats[0].json().get("model").and_then(Json::as_str),
        Some("vendor/primary")
    );
    assert_eq!(
        chats[1].json().get("model").and_then(Json::as_str),
        Some("vendor/fallback")
    );
}

#[test]
fn fallback_transcript_names_fallback_model_as_server() {
    let (_dir, _server, _router, store, outcome) = fallback_case("fallback-transcript");
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    let started = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
        .expect("started");
    assert_eq!(
        field(started, &["payload", "model"]).as_str(),
        Some("vendor/primary")
    );
    let chain = field(started, &["payload", "routing", "fallback_chain"])
        .as_array()
        .expect("chain");
    assert_eq!(chain.len(), 2);
    let fallback_record = detail
        .unmapped
        .iter()
        .find(|record| field_opt(record, "event") == Some("fallback"))
        .expect("fallback record");
    assert_eq!(
        field(fallback_record, &["raw", "trigger"]).as_str(),
        Some("rate_limit")
    );
    let served_record = detail
        .unmapped
        .iter()
        .find(|record| field_opt(record, "event") == Some("fallback_served"))
        .expect("fallback served record");
    assert_eq!(
        field(served_record, &["raw", "served_model"]).as_str(),
        Some("vendor/fallback")
    );
    let tick = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .expect("tick");
    assert_eq!(
        field(tick, &["payload", "cost", "model"]).as_str(),
        Some("vendor/fallback")
    );
}

fn field_opt<'a>(record: &'a Json, key: &str) -> Option<&'a str> {
    record
        .get("raw")
        .and_then(|raw| raw.get(key))
        .and_then(Json::as_str)
}
