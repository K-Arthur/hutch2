use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::multimodal::{ContentBlock, ToolResultMessage};
use hutch_daemon::provider::{Difficulty, ProviderKind, RunRequest, Tier};

use crate::helpers::*;
use crate::provider_support::*;

pub(crate) fn vision_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Relace", 0.000001, 0.000002, 0.0000005));
        }
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("model");
        MockResponse::json(chat_completion_reply("gen-vision", model, "LOOKED"))
    }))
}

fn image_tool_result() -> Vec<ToolResultMessage> {
    let image = hutch_daemon::provider::image::ImageBlock::from_base64(
        "image/png",
        &png_base64(80, 45),
        Some("video keyframe"),
    )
    .expect("png");
    vec![ToolResultMessage::new(
        "mcp-qc-1",
        Some("delivery_check"),
        vec![
            ContentBlock::text("delivery_check: 1 blocking finding; contact sheet attached."),
            ContentBlock::Image(image),
        ],
    )]
}

fn openrouter_vision_model() -> hutch_daemon::provider::types::ModelMetadata {
    model_with(
        "deepseek/deepseek-v4.1-flash-1214",
        Tier::Balanced,
        8_192,
        &["tools", "reasoning", "vision"],
        &["openrouter_tools"],
        &["text", "image"],
    )
}

pub(crate) fn openrouter_text_model() -> hutch_daemon::provider::types::ModelMetadata {
    model_with(
        "vendor/text-only",
        Tier::Cheap,
        4_096,
        &["tools"],
        &["openrouter_tools"],
        &["text"],
    )
}

#[test]
fn tool_result_image_routes_to_vision_model_and_serializes_image_url() {
    let dir = TestDir::new("mm-vision-route");
    let server = vision_server();
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![openrouter_text_model(), openrouter_vision_model()],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["openrouter"], default_rules()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), store, credentials);
    let mut request = RunRequest::new("QC the draft");
    request.tool_results = image_tool_result();
    let decision = router.route(&request).expect("vision route");
    assert_eq!(decision.model.id, "deepseek/deepseek-v4.1-flash-1214");
    assert!(decision.capabilities.supports_vision);
    request.difficulty = Difficulty::Standard;
    router.run_task(request).expect("vision run");
    let body = server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("upstream request")
        .json();
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let tool = messages
        .iter()
        .find(|message| message.get("role").and_then(Json::as_str) == Some("tool"))
        .expect("tool message");
    let parts = tool
        .get("content")
        .and_then(Json::as_array)
        .expect("content array");
    assert!(parts.iter().any(|part| {
        part.get("type").and_then(Json::as_str) == Some("image_url")
            && part
                .get("image_url")
                .and_then(|value| value.get("url"))
                .and_then(Json::as_str)
                .is_some_and(|url| url.starts_with("data:image/png;base64,"))
    }));
    assert!(parts.iter().any(|part| {
        part.get("type").and_then(Json::as_str) == Some("text")
            && part
                .get("text")
                .and_then(Json::as_str)
                .is_some_and(|text| text.contains("contact sheet attached"))
    }));
}

#[test]
fn text_only_route_rejects_tool_images_with_vision_not_supported_before_http() {
    let dir = TestDir::new("mm-vision-reject");
    let server = vision_server();
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![openrouter_text_model()],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["openrouter"], default_rules()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), store, credentials);
    let mut request = RunRequest::new("QC the draft");
    request.difficulty = Difficulty::Trivial;
    request.tool_results = image_tool_result();
    let error = router.run_task(request).expect_err("no vision route");
    assert!(
        error.message.contains("vision_not_supported"),
        "{}",
        error.message
    );
    assert!(server.requests().is_empty());
}

fn role_override_fixture() -> (
    TestDir,
    MockServer,
    MockServer,
    hutch_daemon::provider::Router,
) {
    let dir = TestDir::new("mm-role-vision");
    let cheap_server = vision_server();
    let vision_server = vision_server();
    let cheap = provider_record_with(
        "cheap",
        ProviderKind::OpenRouter,
        cheap_server.url(),
        vec![openrouter_text_model()],
    );
    let vision = provider_record_with(
        "vision",
        ProviderKind::OpenRouter,
        vision_server.url(),
        vec![openrouter_vision_model()],
    );
    setup(
        &dir.app_data(),
        vec![cheap, vision],
        router_for(&["cheap", "vision"], default_rules()),
    );
    let mut roles = BTreeMap::new();
    roles.insert(
        "vision_qc".to_string(),
        Json::object(vec![
            ("provider", Json::string("vision")),
            ("model", Json::string("deepseek-flash")),
        ]),
    );
    write_router_fields(
        &dir.app_data(),
        vec![("roles", Json::Object(roles.into_iter().collect()))],
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), store, credentials);
    (dir, cheap_server, vision_server, router)
}

#[test]
fn vision_qc_role_override_routes_visual_qc_to_configured_vision_model() {
    let (_dir, cheap_server, vision_server, router) = role_override_fixture();
    let mut request = RunRequest::new("QC the draft");
    request.difficulty = Difficulty::Trivial;
    request.tool_results = image_tool_result();
    let decision = router.route(&request).expect("role route");
    assert_eq!(decision.provider.provider.id, "vision");
    assert_eq!(
        decision
            .selected_role
            .as_ref()
            .map(|role| role.role.as_str()),
        Some("vision_qc")
    );
    router.run_task(request).expect("role run");
    assert!(
        cheap_server.requests().is_empty(),
        "text-only provider was called"
    );
    let requests = vision_server.requests();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]
            .json()
            .to_string()
            .contains("data:image/png;base64,")
    );
}

#[test]
fn listing_models_exposes_capability_registry_fields() {
    let dir = TestDir::new("mm-models-caps");
    let server = vision_server();
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![openrouter_vision_model()],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["openrouter"], default_rules()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), store, credentials);
    let list = router.models_json().expect("models");
    let cap = list
        .get("data")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("capabilities"))
        .expect("capabilities");
    assert_eq!(
        cap.get("reasoning_effort_schema").and_then(Json::as_str),
        Some("int_1_100")
    );
    assert_eq!(
        cap.get("supports_vision").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        cap.get("context_window").and_then(Json::as_u64),
        Some(1_048_576)
    );
}
