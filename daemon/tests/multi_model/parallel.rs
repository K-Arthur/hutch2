use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::deepseek::parse_tool_calls;
use hutch_daemon::provider::{ProviderKind, Tier};

use crate::helpers::*;
use crate::provider_support::*;

fn call(id: &str, name: &str, arguments: &str) -> Json {
    let mut entries = vec![
        ("type".to_string(), Json::string("function")),
        (
            "function".to_string(),
            Json::object(vec![
                ("name", Json::string(name)),
                ("arguments", Json::string(arguments)),
            ]),
        ),
    ];
    if !id.is_empty() {
        entries.push(("id".to_string(), Json::string(id)));
    }
    Json::Object(entries)
}

#[test]
fn parses_parallel_single_and_serialized_tool_calls_in_order() {
    let parallel = Json::object(vec![(
        "tool_calls",
        Json::Array(vec![
            call("call-a", "shell", r#"{"command":"echo a"}"#),
            call("call-b", "lookup", r#"{"key":"b"}"#),
        ]),
    )]);
    let calls = parse_tool_calls(&parallel);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].id, "call-a");
    assert_eq!(calls[0].name, "shell");
    assert_eq!(calls[1].id, "call-b");

    let sequential = Json::object(vec![
        ("id", Json::string("call-single")),
        (
            "function_call",
            Json::object(vec![
                ("name", Json::string("lookup")),
                ("arguments", Json::string(r#"{"key":"x"}"#)),
            ]),
        ),
    ]);
    let calls = parse_tool_calls(&sequential);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id, "call-single");
    assert_eq!(calls[0].name, "lookup");

    let serialized = Json::object(vec![(
        "tool_calls",
        Json::string(
            Json::Array(vec![
                call("same", "a", "{}"),
                call("same", "b", "{}"),
                call("", "c", "{}"),
            ])
            .to_string(),
        ),
    )]);
    let calls = parse_tool_calls(&serialized);
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].id, "same");
    assert_eq!(calls[1].id, "same_2");
    assert!(calls[2].id.starts_with("call_"), "{}", calls[2].id);
    assert_eq!(calls[2].name, "c");
}

fn rejecting_parallel_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Relace", 0.000001, 0.000002, 0.0000005));
        }
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("m");
        if body.get("parallel_tool_calls").and_then(Json::as_bool) == Some(true) {
            return MockResponse::status(
                400,
                Json::object(vec![(
                    "error",
                    Json::object(vec![(
                        "message",
                        Json::string("parallel_tool_calls is not supported by this router"),
                    )]),
                )]),
            );
        }
        MockResponse::json(chat_body(
            "gen-serial",
            model,
            Some("Relace"),
            "DONE",
            100,
            10,
            0,
            Some(0.0001),
        ))
    }))
}

fn retry_fixture() -> (ProxyFixture, String) {
    let server = rejecting_parallel_server();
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
        "mm-parallel-retry",
        provider,
        router_for(&["openrouter"], default_rules()),
        server,
    );
    fixture.seeded("run-parallel-retry");
    (fixture, model.id)
}

#[test]
fn proxy_retries_serialized_when_endpoint_rejects_parallel_calls() {
    let (fixture, model_id) = retry_fixture();
    let body = proxy_request(
        &model_id,
        vec![message("user", Json::string("run the tool"))],
        true,
    );
    let (status, response) = fixture.post("run-parallel-retry", &body);
    assert_eq!(status, 200, "{response}");
    let chats = fixture.chat_bodies();
    assert_eq!(chats.len(), 2, "expected one serialized retry");
    assert_eq!(
        chats[0].get("parallel_tool_calls").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        chats[1].get("parallel_tool_calls").and_then(Json::as_bool),
        Some(false)
    );
    let records = fixture.store.records().expect("records");
    assert!(
        records
            .iter()
            .any(|record| record.to_string().contains("tool.parallel_degraded")),
        "visible degradation record missing"
    );
}

#[test]
fn unknown_parallel_capability_omits_parallel_flag() {
    let server = MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Relace", 0.000001, 0.000002, 0.0000005));
        }
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("m");
        MockResponse::json(chat_body(
            "gen-unknown",
            model,
            Some("Relace"),
            "DONE",
            100,
            10,
            0,
            Some(0.0001),
        ))
    }));
    let model = model_with(
        "vendor/unknown-parallel",
        Tier::Balanced,
        8_192,
        &["tools"],
        &["openrouter_tools"],
        &["text"],
    );
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![model.clone()],
    );
    let fixture = proxy_fixture(
        "mm-parallel-unknown",
        provider,
        router_for(&["openrouter"], default_rules()),
        server,
    );
    fixture.seeded("run-parallel-unknown");
    let mut body = proxy_request(
        &model.id,
        vec![message("user", Json::string("run the tool"))],
        true,
    );
    if let Json::Object(entries) = &mut body {
        entries.push(("parallel_tool_calls".to_string(), Json::from(true)));
    }
    let (status, response) = fixture.post("run-parallel-unknown", &body);
    assert_eq!(status, 200, "{response}");
    let chats = fixture.chat_bodies();
    assert_eq!(chats.len(), 1);
    assert!(chats[0].get("parallel_tool_calls").is_none());
}
