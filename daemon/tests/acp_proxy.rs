#[path = "support/mod.rs"]
mod harness_support;
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "acp_proxy_support/mod.rs"]
mod proxy_support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hutch_daemon::json::Json;
use hutch_daemon::store::{RunDetail, Store};
use hutch_daemon::supervisor::{FailureKind, Supervisor, SupervisorConfig, paths};

use harness_support::TestDir;
use provider_support::*;
use proxy_support::*;

fn assert_run_attribution_and_decision(detail: &RunDetail) {
    let started = payload(detail, "run.started");
    assert_eq!(started.get("bot_id").and_then(Json::as_str), Some("bot-a"));
    assert_eq!(
        started.get("provider").and_then(Json::as_str),
        Some("openrouter")
    );
    assert_eq!(
        started.get("model").and_then(Json::as_str),
        Some("vendor/cheap")
    );
    let decision = payload(detail, "routing.decision");
    assert_eq!(
        nested(decision, &["assembly", "stable_layers"])
            .as_array()
            .map(<[Json]>::len),
        Some(1)
    );
}

fn assert_tick_cost(detail: &RunDetail) {
    let cost = payload(detail, "budget.tick").get("cost").expect("cost");
    assert_eq!(
        cost.get("generation_id").and_then(Json::as_str),
        Some("gen-proxy-1")
    );
    assert_eq!(
        cost.get("serving_endpoint").and_then(Json::as_str),
        Some("Relace")
    );
    assert_eq!(
        cost.get("cached_input_tokens").and_then(Json::as_u64),
        Some(800)
    );
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(true)
    );
    let computed = cost
        .get("computed_usd")
        .and_then(Json::as_f64)
        .expect("computed");
    assert!((computed - 0.000021).abs() < 1e-12, "{computed}");
}

fn assert_cache_record(detail: &RunDetail) {
    let cache = payload(detail, "cache.measurement");
    assert_eq!(
        cache.get("cache_read_state").and_then(Json::as_str),
        Some("measured")
    );
    assert_eq!(
        cache.get("cache_read_tokens").and_then(Json::as_u64),
        Some(800)
    );
    assert_eq!(
        cache.get("cache_read_field").and_then(Json::as_str),
        Some("usage.prompt_tokens_details.cached_tokens")
    );
    assert_eq!(
        cache.get("mechanism").and_then(Json::as_str),
        Some("pass_through")
    );
    assert_eq!(
        cache
            .get("prefix_layers")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(1)
    );
    assert_eq!(
        cache.get("cache_rate_per_token").and_then(Json::as_f64),
        Some(CACHE_RATE)
    );
    assert_eq!(
        cache.get("unpriced_cache_tokens").and_then(Json::as_u64),
        Some(0)
    );
}

#[test]
fn tool_carrying_request_passes_reasoning_content_back_in_full() {
    let server = costing_server(Some(0), "Relace");
    let provider = proxied_provider(server.url(), vec![cached_model("vendor/cheap")]);
    let router = sticky_router("openrouter", "bot-a", "vendor/cheap");
    let request = reasoning_proxy_request("vendor/cheap");
    let harness = Harness::new("proxy-reasoning", provider, router, &request);
    let detail = harness.run("Use the shell tool.", "bot-a");
    assert_eq!(detail.run.state, "completed", "{:?}", detail.unmapped);
    let chat = server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat request");
    let body = chat.json();
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let assistant = messages
        .iter()
        .find(|message| message.get("role").and_then(Json::as_str) == Some("assistant"))
        .expect("assistant message");
    assert_eq!(
        assistant.get("reasoning_content").and_then(Json::as_str),
        Some(REASONING_TEXT)
    );
    assert_eq!(
        assistant
            .get("tool_calls")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(1)
    );
    assert!(messages.iter().any(|message| {
        message.get("role").and_then(Json::as_str) == Some("tool")
            && message.get("tool_call_id").and_then(Json::as_str) == Some("call-1")
    }));
    assert!(body.get("tools").and_then(Json::as_array).is_some());
}

const REASONING_TEXT: &str =
    "Full reasoning block that must be passed back verbatim on the tool call.";

fn reasoning_proxy_request(model: &str) -> Json {
    let mut request = proxy_request(model);
    let Json::Object(entries) = &mut request else {
        return request;
    };
    if let Some((_, messages)) = entries.iter_mut().find(|(key, _)| key == "messages")
        && let Json::Array(items) = messages
    {
        items.push(Json::object(vec![
            ("role", Json::string("assistant")),
            ("content", Json::string("")),
            ("reasoning_content", Json::string(REASONING_TEXT)),
            (
                "tool_calls",
                Json::Array(vec![Json::object(vec![
                    ("id", Json::string("call-1")),
                    ("type", Json::string("function")),
                    (
                        "function",
                        Json::object(vec![
                            ("name", Json::string("shell")),
                            ("arguments", Json::string("{\"command\":\"echo hi\"}")),
                        ]),
                    ),
                ])]),
            ),
        ]));
        items.push(Json::object(vec![
            ("role", Json::string("tool")),
            ("tool_call_id", Json::string("call-1")),
            ("name", Json::string("shell")),
            ("content", Json::string("hi")),
        ]));
    }
    request
}

fn assert_upstream_request(server: MockServer) {
    let chat = server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat request");
    assert_eq!(chat.header("authorization"), Some("Bearer bot-a-secret"));
    let body = chat.json();
    assert_eq!(
        body.get("model").and_then(Json::as_str),
        Some("vendor/cheap")
    );
    let routing = body.get("provider").expect("routing object");
    assert_eq!(
        routing.get("data_collection").and_then(Json::as_str),
        Some("deny")
    );
    assert_eq!(
        routing.get("require_parameters").and_then(Json::as_bool),
        Some(true)
    );
    assert!(
        routing
            .get("max_price")
            .and_then(|price| price.get("request"))
            .and_then(Json::as_f64)
            .is_some_and(|cap| cap <= 0.5)
    );
    assert!(body.get("tools").and_then(Json::as_array).is_some());
}

fn assert_config_and_rollups(harness: &Harness) {
    let config_text = std::fs::read_to_string(harness.app_data.join("zeroclaw/config.toml"))
        .expect("config.toml");
    assert!(config_text.contains("model_provider = \"custom.hutch_64656661756c74\""));
    assert!(config_text.contains("uri = \"http://127.0.0.1:"));
    assert!(!config_text.contains("providers.models.openrouter"));
    assert!(!config_text.contains("api_key"));
    assert!(!config_text.contains("bot-a-secret"));
    let store = Store::open(paths::transcript_path(&harness.app_data)).expect("store");
    let rollups = store.rollups().expect("rollups");
    let bot = rollups
        .bots
        .iter()
        .find(|rollup| rollup.scope_id == "bot-a")
        .expect("bot rollup");
    assert!((bot.total.spent_usd().expect("spent") - 0.000021).abs() < 1e-12);
    assert!(harness.credentials.contains_secret("bot-a-secret"));
}

#[test]
fn acp_proxied_run_records_cost_cache_and_bot_attribution() {
    let server = costing_server(Some(800), "Relace");
    let provider = proxied_provider(server.url(), vec![cached_model("vendor/cheap")]);
    let router = sticky_router("openrouter", "bot-a", "vendor/cheap");
    let harness = Harness::new(
        "proxy-cost",
        provider,
        router,
        &proxy_request("vendor/cheap"),
    );
    let detail = harness.run("Reply with PONG.", "bot-a");
    assert_eq!(detail.run.state, "completed", "{:?}", detail.unmapped);
    assert_run_attribution_and_decision(&detail);
    assert_tick_cost(&detail);
    assert_cache_record(&detail);
    assert_upstream_request(server);
    assert_config_and_rollups(&harness);
}

fn fallback_server(counter: Arc<AtomicUsize>) -> MockServer {
    MockServer::start(Arc::new(move |request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body(
                "Relace",
                PROMPT_RATE,
                COMPLETION_RATE,
                CACHE_RATE,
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
        counter.fetch_add(1, Ordering::SeqCst);
        mock_response(sse_chat(
            "gen-fallback",
            &model,
            Some("Relace"),
            "FALLBACK",
            200,
            5,
            Some(0),
            None,
        ))
    }))
}

fn assert_fallback_records(detail: &RunDetail, server: MockServer) {
    let fallback = payload(detail, "routing.fallback");
    assert_eq!(
        fallback.get("trigger").and_then(Json::as_str),
        Some("rate_limit")
    );
    assert_eq!(
        fallback.get("to_model").and_then(Json::as_str),
        Some("vendor/fallback")
    );
    let served = payload(detail, "routing.fallback_served");
    assert_eq!(
        served.get("served_model").and_then(Json::as_str),
        Some("vendor/fallback")
    );
    let cost = payload(detail, "budget.tick").get("cost").expect("cost");
    assert_eq!(
        cost.get("model").and_then(Json::as_str),
        Some("vendor/fallback")
    );
    let chat_models: Vec<String> = server
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .map(|request| {
            request
                .json()
                .get("model")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        })
        .collect();
    assert_eq!(chat_models, vec!["vendor/primary", "vendor/fallback"]);
}

#[test]
fn forced_fallback_on_proxied_call_names_the_serving_model() {
    let calls = Arc::new(AtomicUsize::new(0));
    let server = fallback_server(Arc::clone(&calls));
    let provider = with_fallbacks(
        proxied_provider(
            server.url(),
            vec![
                cached_model("vendor/primary"),
                cached_model("vendor/fallback"),
            ],
        ),
        "bot-a",
        &["vendor/primary", "vendor/fallback"],
    );
    let router = sticky_router("openrouter", "bot-a", "vendor/primary");
    let harness = Harness::new(
        "proxy-fallback",
        provider,
        router,
        &proxy_request("vendor/primary"),
    );
    let detail = harness.run("fallback task", "bot-a");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_fallback_records(&detail, server);
}

#[test]
fn supervisor_refuses_to_start_when_proxy_cannot_bind() {
    let dir = TestDir::new("proxy-bind-fail");
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = occupied.local_addr().expect("addr").port();
    let mut settings = SupervisorConfig::new(dir.app_data());
    settings.proxy_port = Some(port);
    let error = match Supervisor::new(settings) {
        Ok(_) => panic!("bind must fail closed"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("proxy"), "{error}");
    let state = std::fs::read_to_string(paths::state_path(&dir.app_data())).expect("state");
    let value = hutch_daemon::json::parse(&state).expect("state json");
    assert_eq!(
        value
            .get("failure")
            .and_then(|failure| failure.get("kind"))
            .and_then(Json::as_str),
        Some(FailureKind::SpawnFailed.as_str())
    );
    assert!(
        value
            .get("failure")
            .and_then(|failure| failure.get("message"))
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("proxy")
    );
}
