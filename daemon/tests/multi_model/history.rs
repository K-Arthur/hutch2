use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{ProviderKind, Tier};

use crate::helpers::*;
use crate::provider_support::*;

fn history_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Relace", 0.000001, 0.000002, 0.0000005));
        }
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("m");
        MockResponse::json(chat_completion_reply("gen-history", model, "OK"))
    }))
}

fn image_part() -> Json {
    let encoded = png_base64(20, 10);
    Json::object(vec![
        ("type", Json::string("image_url")),
        (
            "image_url",
            Json::object(vec![(
                "url",
                Json::string(format!("data:image/png;base64,{encoded}")),
            )]),
        ),
    ])
}

fn tool_message(id: &str, text: &str) -> Json {
    Json::object(vec![
        ("role", Json::string("tool")),
        ("tool_call_id", Json::string(id)),
        ("name", Json::string("delivery_check")),
        (
            "content",
            Json::Array(vec![
                Json::object(vec![
                    ("type", Json::string("text")),
                    ("text", Json::string(text)),
                ]),
                image_part(),
            ]),
        ),
    ])
}

fn history_fixture(name: &str) -> (ProxyFixture, String) {
    let server = history_server();
    let model = model_with(
        "deepseek/deepseek-v4.1-flash-1214",
        Tier::Balanced,
        8_192,
        &["tools", "reasoning", "vision"],
        &["openrouter_tools"],
        &["text", "image"],
    );
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![model.clone()],
    );
    let fixture = proxy_fixture(
        name,
        provider,
        router_for(&["openrouter"], default_rules()),
        server,
    );
    (fixture, model.id)
}

#[test]
fn proxy_keeps_recent_tool_images_and_collapses_old_ones_to_artifact_markers() {
    let (fixture, model_id) = history_fixture("mm-history-images");
    fixture.seeded("run-history");
    let mut messages = vec![
        message("system", Json::string("Be careful.")),
        message("user", Json::string("start")),
        message("assistant", Json::string("old step")),
        tool_message("old-1", "old contact sheet"),
    ];
    for index in 0..5 {
        messages.push(message("assistant", Json::string(format!("step {index}"))));
        messages.push(message("user", Json::string(format!("next {index}"))));
    }
    messages.push(message("assistant", Json::string("recent step")));
    messages.push(tool_message("recent-1", "recent contact sheet"));
    messages.push(message("user", Json::string("continue")));
    let body = proxy_request(&model_id, messages, true);
    let (status, response) = fixture.post("run-history", &body);
    assert_eq!(status, 200, "{response}");
    let chat = fixture
        .chat_bodies()
        .into_iter()
        .next()
        .expect("chat request");
    let sent = chat
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let old = sent
        .iter()
        .find(|item| item.get("tool_call_id").and_then(Json::as_str) == Some("old-1"))
        .expect("old tool message");
    let old_text = old
        .get("content")
        .and_then(Json::as_str)
        .expect("collapsed text");
    assert!(old_text.contains("[observation collapsed:"), "{old_text}");
    assert!(old_text.contains("image artifact_id=sha256:"), "{old_text}");
    assert!(!old_text.contains("data:image/png;base64,"), "{old_text}");
    let recent = sent
        .iter()
        .find(|item| item.get("tool_call_id").and_then(Json::as_str) == Some("recent-1"))
        .expect("recent tool message");
    let parts = recent
        .get("content")
        .and_then(Json::as_array)
        .expect("recent image array");
    assert!(parts.iter().any(|part| {
        part.get("type").and_then(Json::as_str) == Some("image_url")
            && part.to_string().contains("data:image/png;base64,")
    }));
}

#[test]
fn proxy_refuses_remote_image_url_before_upstream() {
    let server = history_server();
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![model_with(
            "deepseek/deepseek-v4.1-flash-1214",
            Tier::Balanced,
            8_192,
            &["tools", "vision"],
            &["openrouter_tools"],
            &["text", "image"],
        )],
    );
    let fixture = proxy_fixture(
        "mm-remote-image",
        provider,
        router_for(&["openrouter"], default_rules()),
        server,
    );
    fixture.seeded("run-remote");
    let body = proxy_request(
        "deepseek/deepseek-v4.1-flash-1214",
        vec![message(
            "user",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string("image_url")),
                (
                    "image_url",
                    Json::object(vec![("url", Json::string("https://example.invalid/a.png"))]),
                ),
            ])]),
        )],
        false,
    );
    let (status, response) = fixture.post("run-remote", &body);
    assert_ne!(status, 200, "{response}");
    assert!(response.contains("image_unsupported"), "{response}");
    assert!(
        fixture.server.requests().is_empty(),
        "remote image reached provider"
    );
}
