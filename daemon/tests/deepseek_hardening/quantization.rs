use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{Difficulty, RunRequest, Tier};

use crate::harness::*;
use crate::provider_support::*;

const CHAT_MODEL: &str = "deepseek/deepseek-v4.1-flash";

fn model_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Test", 0.0000001, 0.000001, 0.00000005));
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or(CHAT_MODEL);
        MockResponse::json(json_chat_reply("gen-q", model, "DONE", 5))
    }))
}

fn request(model: &str) -> RunRequest {
    let mut request = RunRequest::new("quantization check");
    request.difficulty = Difficulty::Trivial;
    let _ = model;
    request
}

#[test]
fn deepseek_route_excludes_4bit_endpoints_but_keeps_unknown() {
    let server = model_server();
    let provider = deepseek_provider(server.url(), vec![deepseek_model(CHAT_MODEL)]);
    let fixture = fixture_with_server(
        "ds-quantization",
        provider,
        sticky("openrouter", CHAT_MODEL),
        server,
    );
    let router = make_router(
        &fixture.app_data,
        Arc::clone(&fixture.store),
        Arc::clone(&fixture.credentials),
    );
    let mut direct = request(CHAT_MODEL);
    direct.difficulty = Difficulty::Standard;
    let decision = router.route(&direct).expect("route");
    let quantizations = decision
        .routing
        .quantizations
        .as_ref()
        .expect("deepseek quantizations filter");
    assert!(
        !quantizations
            .iter()
            .any(|value| value == "fp4" || value == "int4")
    );
    assert!(quantizations.iter().any(|value| value == "unknown"));
    router.run_task(direct).expect("run");
    let chat = fixture
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat");
    let body = request_body(&chat);
    let list = body
        .get("provider")
        .and_then(|provider| provider.get("quantizations"))
        .and_then(Json::as_array)
        .expect("provider.quantizations");
    let values: Vec<&str> = list.iter().filter_map(Json::as_str).collect();
    assert!(!values.contains(&"fp4"), "{values:?}");
    assert!(!values.contains(&"int4"), "{values:?}");
    assert!(values.contains(&"unknown"), "{values:?}");
}

#[test]
fn non_deepseek_routes_do_not_get_a_quantization_filter() {
    let server = model_server();
    let model = model_record(
        "vendor/cheap",
        Tier::Cheap,
        100_000,
        8_192,
        &["tools"],
        &["openrouter_tools"],
    );
    let provider = deepseek_provider(server.url(), vec![model]);
    let fixture = fixture_with_server(
        "other-quantization",
        provider,
        sticky("openrouter", "vendor/cheap"),
        server,
    );
    let router = make_router(
        &fixture.app_data,
        Arc::clone(&fixture.store),
        Arc::clone(&fixture.credentials),
    );
    router.run_task(request("vendor/cheap")).expect("run");
    let chat = fixture
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat");
    let body = request_body(&chat);
    let provider = body.get("provider").expect("provider object");
    assert!(provider.get("quantizations").is_none());
}
