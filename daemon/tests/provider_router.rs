#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{
    AuthMethod, BotChoice, Difficulty, FetchOptions, ModelSpec, ProviderKind, Router, RunRequest,
    SystemHttp, Tier, fetch_provider, load_provider_file, provider_path, render, render_seed,
    write_router_config,
};
use hutch_daemon::store::Store;

use support::*;

fn openrouter_models_response() -> Json {
    let entry = Json::object(vec![
        ("id", Json::string("vendor/cheap")),
        ("name", Json::string("Vendor Cheap")),
        ("context_length", Json::from(123_456)),
        (
            "top_provider",
            Json::object(vec![("max_completion_tokens", Json::from(4321))]),
        ),
        (
            "pricing",
            Json::object(vec![
                ("prompt", Json::string("0.0000001")),
                ("completion", Json::string("0.0000002")),
                ("input_cache_read", Json::string("0.00000001")),
            ]),
        ),
        (
            "architecture",
            Json::object(vec![
                ("input_modalities", Json::Array(vec![Json::string("text")])),
                ("output_modalities", Json::Array(vec![Json::string("text")])),
            ]),
        ),
        (
            "supported_parameters",
            Json::Array(vec![
                Json::string("tools"),
                Json::string("structured_outputs"),
                Json::string("temperature"),
            ]),
        ),
    ]);
    Json::object(vec![("data", Json::Array(vec![entry]))])
}

#[test]
fn live_metadata_is_fetched_without_hand_set_context_window() {
    let dir = TestDir::new("metadata");
    let server = MockServer::start(Arc::new(|req| {
        if req.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Relace", 0.0000001, 0.0000002, 0.00000001));
        }
        MockResponse::json(openrouter_models_response())
    }));
    let credentials = Arc::new(MemoryCredentials::new().with("env:FETCH_KEY", "fetch-secret"));
    let record = fetch_provider(
        &dir.app_data(),
        FetchOptions {
            provider_id: "openrouter".to_string(),
            kind: Some(ProviderKind::OpenRouter),
            display_name: Some("OpenRouter".to_string()),
            api_base: Some(format!("{}/v1", server.url())),
            auth_method: Some(AuthMethod::ApiKey),
            credential_ref: Some("env:FETCH_KEY".to_string()),
            models: vec![ModelSpec {
                id: "vendor/cheap".to_string(),
                tier: Tier::Cheap,
            }],
            sort: None,
            ..Default::default()
        },
        &SystemHttp,
        credentials.as_ref(),
    )
    .expect("fetch");
    let model = &record.models[0];
    assert_eq!(model.context_length, 123_456);
    assert_eq!(model.max_output_tokens, 4321);
    assert_eq!(model.metadata_source, "live");
    assert!(model.fetched_at.is_some());
    assert_eq!(model.pricing.source, "provider_models_api");
    assert_eq!(model.pricing.prompt_per_token, 0.0000001);
    assert!(model.caching.supported);
    let text = std::fs::read_to_string(provider_path(&dir.app_data(), "openrouter"))
        .expect("provider file");
    assert!(!text.contains("context_window"));
    assert!(text.contains("123456"));
    assert_eq!(
        server.requests()[0].header("authorization"),
        Some("Bearer fetch-secret")
    );
}

fn switch_env(dir: &TestDir) -> (MockServer, MockServer, Router, Arc<Store>) {
    let anthropic = MockServer::start(Arc::new(|req| {
        let body = req.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(anthropic_body("msg-1", model, "PONG", 100, 10))
    }));
    let openai = MockServer::start(Arc::new(|req| {
        let body = req.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(chat_body("chat-1", model, None, "PONG", 100, 10, 0, None))
    }));
    let a = provider_record(
        "anthropic",
        ProviderKind::Anthropic,
        &format!("{}/v1", anthropic.url()),
        "env:ANTHROPIC_TEST",
        vec![model(
            "claude-cheap",
            Tier::Cheap,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    let o = provider_record(
        "openai",
        ProviderKind::OpenAi,
        &format!("{}/v1", openai.url()),
        "env:OPENAI_TEST",
        vec![model(
            "gpt-cheap",
            Tier::Cheap,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    setup(
        &dir.app_data(),
        vec![a, o],
        router_config(&["anthropic", "openai"], default_rules(), BTreeMap::new()),
    );
    let credentials = Arc::new(
        MemoryCredentials::new()
            .with("env:ANTHROPIC_TEST", "anth-secret")
            .with("env:OPENAI_TEST", "open-secret"),
    );
    let store = open_store(&dir.app_data());
    let router = make_router(&dir.app_data(), Arc::clone(&store), credentials);
    (anthropic, openai, router, store)
}

#[test]
fn same_task_runs_on_two_providers_by_config_change_only() {
    let dir = TestDir::new("switch");
    let (anthropic, openai, router, store) = switch_env(&dir);
    let first = run_trivial(&router, "the same task");
    assert_eq!(field(&first, &["provider"]).as_str(), Some("anthropic"));
    assert_eq!(
        field(&first, &["served_model"]).as_str(),
        Some("claude-cheap")
    );
    write_router_config(
        &dir.app_data(),
        &router_config(&["openai", "anthropic"], default_rules(), BTreeMap::new()),
    )
    .expect("config change");
    let second = run_trivial(&router, "the same task");
    assert_eq!(field(&second, &["provider"]).as_str(), Some("openai"));
    assert_eq!(
        field(&second, &["served_model"]).as_str(),
        Some("gpt-cheap")
    );
    assert_eq!(anthropic.requests().len(), 1);
    assert_eq!(openai.requests().len(), 1);
    assert_eq!(
        anthropic.requests()[0].header("x-api-key"),
        Some("anth-secret")
    );
    assert_eq!(
        openai.requests()[0].header("authorization"),
        Some("Bearer open-secret")
    );
    let records = store.records().expect("records");
    let starts: Vec<_> = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("run.started"))
        .collect();
    assert_eq!(starts.len(), 2);
    assert_eq!(
        field(starts[0], &["payload", "provider"]).as_str(),
        Some("anthropic")
    );
    assert_eq!(
        field(starts[1], &["payload", "provider"]).as_str(),
        Some("openai")
    );
}

fn difficulty_env(dir: &TestDir) -> (MockServer, Router) {
    let server = openrouter_server("Relace");
    let provider = openrouter_record(
        server.url(),
        vec![
            model(
                "vendor/cheap",
                Tier::Cheap,
                100_000,
                0.00000002,
                0.0000005,
                &[],
                &["none"],
            ),
            model(
                "vendor/strong",
                Tier::Frontier,
                200_000,
                0.00000005,
                0.0000005,
                &[],
                &["none"],
            ),
        ],
    );
    let mut bots = BTreeMap::new();
    bots.insert(
        "sticky".to_string(),
        BotChoice {
            sticky: true,
            provider: Some("openrouter".to_string()),
            model: Some("vendor/cheap".to_string()),
            variant: None,
            zdr: None,
            persistent: false,
        },
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), bots),
    );
    let router = make_router(
        &dir.app_data(),
        open_store(&dir.app_data()),
        openrouter_credentials(),
    );
    (server, router)
}

#[test]
fn difficulty_routes_trivial_cheap_and_hard_strong() {
    let dir = TestDir::new("difficulty");
    let (_server, router) = difficulty_env(&dir);
    let trivial = run_trivial(&router, "say ping");
    assert_eq!(
        field(&trivial, &["served_model"]).as_str(),
        Some("vendor/cheap")
    );
    assert_eq!(field(&trivial, &["tier"]).as_str(), Some("cheap"));
    assert!(
        field(&trivial, &["reason"])
            .as_str()
            .unwrap()
            .contains("trivial-cheap")
    );
    let mut hard = RunRequest::new("prove a hard theorem");
    hard.difficulty = Difficulty::Hard;
    let strong = router.run_task(hard).expect("hard").to_json();
    assert_eq!(
        field(&strong, &["served_model"]).as_str(),
        Some("vendor/strong")
    );
    assert_eq!(field(&strong, &["tier"]).as_str(), Some("frontier"));
    let records = open_store(&dir.app_data()).records().expect("records");
    assert!(records.iter().any(|record| {
        record.get("type").and_then(Json::as_str) == Some("run.started")
            && record
                .get("source")
                .and_then(|s| s.get("ref"))
                .and_then(Json::as_str)
                == Some("router")
    }));
}

#[test]
fn sticky_pin_is_not_overridden_by_a_hard_route() {
    let dir = TestDir::new("sticky");
    let (_server, router) = difficulty_env(&dir);
    let mut pinned = RunRequest::new("prove a hard theorem");
    pinned.difficulty = Difficulty::Hard;
    pinned.bot_id = "sticky".to_string();
    let outcome = router.run_task(pinned).expect("pinned").to_json();
    assert_eq!(
        field(&outcome, &["served_model"]).as_str(),
        Some("vendor/cheap")
    );
    assert!(
        field(&outcome, &["reason"])
            .as_str()
            .unwrap()
            .contains("pinned")
    );
}

#[test]
fn zeroclaw_config_uses_live_context_and_points_at_the_proxy() {
    let dir = TestDir::new("zeroclaw");
    let proxy = "http://127.0.0.1:43210/v1";
    assert!(
        render(&dir.app_data(), proxy)
            .expect("render none")
            .is_none()
    );
    let seed = render_seed(proxy);
    assert!(
        seed.text
            .contains("model_provider = \"custom.hutch_64656661756c74\"")
    );
    assert!(seed.text.contains(&format!("uri = \"{proxy}\"")));
    let server = openrouter_server("Relace");
    let provider = openrouter_record(
        server.url(),
        vec![model(
            "vendor/cheap",
            Tier::Cheap,
            123_456,
            0.00000002,
            0.0000005,
            &[],
            &["none"],
        )],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), BTreeMap::new()),
    );
    let rendered = render(&dir.app_data(), proxy)
        .expect("render")
        .expect("some");
    assert!(rendered.text.contains("context_window = 123456"));
    assert!(rendered.text.contains("max_tokens = 4096"));
    assert!(rendered.text.contains("model = \"vendor/cheap\""));
    assert!(
        rendered
            .text
            .contains("model_provider = \"custom.hutch_64656661756c74\"")
    );
    assert!(rendered.text.contains(&format!("uri = \"{proxy}\"")));
    assert!(!rendered.text.contains("providers.models.openrouter"));
    assert!(!rendered.text.contains("api_key"));
    assert!(!rendered.text.contains("1048576"));
    assert_eq!(rendered.credential_ref, None);
    let _ = load_provider_file(&provider_path(&dir.app_data(), "openrouter"));
}
