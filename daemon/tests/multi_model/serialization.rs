use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::multimodal::{ContentBlock, ToolResultMessage};
use hutch_daemon::provider::{ProviderKind, RunRequest, Tier, image::ImageBlock};

use crate::helpers::*;
use crate::provider_support::*;

fn chat_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("model");
        if request.path.ends_with("/messages") {
            MockResponse::json(anthropic_body("msg-mm", model, "OK", 10, 5))
        } else {
            MockResponse::json(chat_completion_reply("gen-mm", model, "OK"))
        }
    }))
}

fn direct_deepseek_fixture(
    name: &str,
    max_output: u32,
) -> (
    crate::provider_support::TestDir,
    MockServer,
    hutch_daemon::provider::Router,
    Arc<hutch_daemon::store::Store>,
) {
    let dir = TestDir::new(name);
    let server = chat_server();
    let model = model_with(
        "deepseek-v4.1-flash-1214",
        Tier::Balanced,
        max_output,
        &["tools", "structured_outputs", "reasoning", "vision"],
        &["openai_functions"],
        &["text", "image"],
    );
    let provider = provider_record_with("deepseek", ProviderKind::Other, server.url(), vec![model]);
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["deepseek"], default_rules()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), Arc::clone(&store), credentials);
    (dir, server, router, store)
}

#[test]
fn deepseek_flash_serializes_reasoning_effort_as_integer_one_to_hundred() {
    let (_dir, server, router, _store) = direct_deepseek_fixture("mm-ds-int", 8_192);
    for (input, expected) in [
        ("fast", 25u64),
        ("balanced", 50),
        ("deep", 75),
        ("max", 100),
        ("37", 37),
    ] {
        let mut request = RunRequest::new("plan a cut");
        request.reasoning_effort = Some(input.to_string());
        router.run_task(request).expect("run");
        let body = server
            .requests()
            .last()
            .map(|request| request.json())
            .expect("request");
        assert_eq!(
            body.get("reasoning_effort"),
            Some(&Json::from(expected)),
            "{input}"
        );
        assert!(
            body.get("reasoning").is_none(),
            "{input}: nested reasoning sent"
        );
        assert!(
            body.get("max_tokens")
                .and_then(Json::as_u64)
                .is_some_and(|value| value > 256),
            "{input}: DeepSeek headroom missing"
        );
    }
}

#[test]
fn invalid_reasoning_effort_fails_before_provider_spend() {
    let (_dir, server, router, _store) = direct_deepseek_fixture("mm-ds-invalid", 8_192);
    for raw in ["0", "101", "1.5", "extreme", "-3"] {
        let mut request = RunRequest::new("plan");
        request.reasoning_effort = Some(raw.to_string());
        let error = router.run_task(request).expect_err("invalid effort");
        assert!(
            error.message.contains("invalid_reasoning_effort"),
            "{raw}: {}",
            error.message
        );
    }
    assert!(
        server.requests().is_empty(),
        "invalid effort reached provider"
    );
}

fn anthropic_fixture(
    name: &str,
    max_output: u32,
) -> (TestDir, MockServer, hutch_daemon::provider::Router) {
    let dir = TestDir::new(name);
    let server = chat_server();
    let model = model_with(
        "claude-sonnet-4-5",
        Tier::Balanced,
        max_output,
        &["tools", "reasoning", "vision"],
        &["anthropic_tools"],
        &["text", "image"],
    );
    let provider = provider_record_with(
        "anthropic",
        ProviderKind::Anthropic,
        server.url(),
        vec![model],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["anthropic"], default_rules()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), store, credentials);
    (dir, server, router)
}

#[test]
fn anthropic_maps_effort_to_thinking_budget_and_accepts_native_images() {
    let (_dir, server, router) = anthropic_fixture("mm-anthropic", 32_000);
    let encoded = png_base64(64, 36);
    let image =
        ImageBlock::from_base64("image/png", &encoded, Some("contact sheet")).expect("valid png");
    let mut request = RunRequest::new("inspect frame");
    request.max_tokens = 1_000;
    request.reasoning_effort = Some("deep".to_string());
    request.attachments = vec![ContentBlock::Image(image.clone())];
    request.tool_results = vec![ToolResultMessage::new(
        "tool-1",
        Some("delivery_check"),
        vec![
            ContentBlock::text("frame attached"),
            ContentBlock::Image(image.clone()),
        ],
    )];
    router.run_task(request).expect("anthropic run");
    let body = server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/messages"))
        .expect("anthropic request")
        .json();
    assert_eq!(
        body.get("thinking")
            .and_then(|value| value.get("budget_tokens"))
            .and_then(Json::as_u64),
        Some(8_192)
    );
    assert_eq!(body.get("max_tokens").and_then(Json::as_u64), Some(8_448));
    assert_anthropic_messages(&body, &encoded);
}

fn assert_anthropic_messages(body: &Json, encoded: &str) {
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let content = messages[0]
        .get("content")
        .and_then(Json::as_array)
        .expect("content parts");
    assert!(content.iter().any(|part| {
        part.get("type").and_then(Json::as_str) == Some("image")
            && part
                .get("source")
                .and_then(|source| source.get("media_type"))
                .and_then(Json::as_str)
                == Some("image/png")
    }));
    for part in content {
        if let Some(text) = part.get("text").and_then(Json::as_str) {
            assert!(!text.contains(encoded), "base64 leaked into text tokens");
        }
    }
    let tool_content = messages[1]
        .get("content")
        .and_then(Json::as_array)
        .expect("tool content");
    assert!(
        tool_content
            .iter()
            .any(
                |part| part.get("type").and_then(Json::as_str) == Some("tool_result")
                    && part.to_string().contains("\"type\":\"image\"")
            )
    );
}

#[test]
fn anthropic_budget_exceeding_model_limit_fails_before_spend() {
    let (_dir, server, router) = anthropic_fixture("mm-anthropic-budget", 4_000);
    let mut request = RunRequest::new("deep reasoning");
    request.reasoning_effort = Some("max".to_string());
    let error = router.run_task(request).expect_err("budget too large");
    assert!(
        error.message.contains("invalid_reasoning_effort"),
        "{}",
        error.message
    );
    assert!(server.requests().is_empty());
}

#[test]
fn openai_chat_uses_top_level_discrete_reasoning_effort() {
    let dir = TestDir::new("mm-openai-effort");
    let server = chat_server();
    let model = model_with(
        "gpt-5.1",
        Tier::Balanced,
        16_000,
        &["tools", "reasoning", "vision"],
        &["openai_functions"],
        &["text", "image"],
    );
    let provider = provider_record_with("openai", ProviderKind::OpenAi, server.url(), vec![model]);
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["openai"], default_rules()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), store, credentials);
    let mut request = RunRequest::new("plan");
    request.reasoning_effort = Some("balanced".to_string());
    router.run_task(request).expect("run");
    let body = server
        .requests()
        .last()
        .map(|request| request.json())
        .expect("request");
    assert_eq!(
        body.get("reasoning_effort").and_then(Json::as_str),
        Some("medium")
    );
    assert!(body.get("reasoning").is_none());
}
