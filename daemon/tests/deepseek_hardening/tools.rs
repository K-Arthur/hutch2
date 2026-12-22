use std::sync::Arc;

use hutch_daemon::json::Json;

use crate::harness::*;
use crate::provider_support::*;

const CHAT_MODEL: &str = "deepseek/deepseek-v4.1-flash";

fn valid_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Test", 0.0000001, 0.000001, 0.00000005));
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or(CHAT_MODEL);
        MockResponse::json(json_chat_reply("gen-1", model, "DONE", 5))
    }))
}

fn fixture(name: &str) -> Fixture {
    let server = valid_server();
    let provider = deepseek_provider(server.url(), vec![deepseek_model(CHAT_MODEL)]);
    let router = sticky("openrouter", CHAT_MODEL);
    fixture_with_server(name, provider, router, server)
}

fn tool_call(id: &str, command: &str) -> Json {
    Json::object(vec![
        ("id", Json::string(id)),
        ("type", Json::string("function")),
        (
            "function",
            Json::object(vec![
                ("name", Json::string("shell")),
                (
                    "arguments",
                    Json::string(format!(r#"{{"command":"{command}"}}"#)),
                ),
            ]),
        ),
    ])
}

fn parallel_body() -> Json {
    let assistant = Json::object(vec![
        ("role", Json::string("assistant")),
        ("content", Json::string("")),
        (
            "tool_calls",
            Json::Array(vec![
                tool_call("call-a", "echo a"),
                tool_call("call-b", "echo b"),
            ]),
        ),
    ]);
    let first_result = Json::object(vec![
        ("role", Json::string("tool")),
        ("tool_call_id", Json::string("call-a")),
        ("name", Json::string("shell")),
        ("content", Json::string("Denied by user; failed")),
    ]);
    proxy_body(
        CHAT_MODEL,
        vec![
            message("system", "You are Hutch."),
            message("user", "Run both shell calls."),
            assistant,
            first_result,
        ],
        true,
        false,
    )
}

fn chat_request_body(fixture: &Fixture) -> Json {
    let chat = fixture
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat request");
    request_body(&chat)
}

fn tool_results(body: &Json) -> Vec<(String, String)> {
    body.get("messages")
        .and_then(Json::as_array)
        .expect("messages")
        .iter()
        .filter(|message| message.get("role").and_then(Json::as_str) == Some("tool"))
        .map(|message| {
            (
                message
                    .get("tool_call_id")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
                message
                    .get("content")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect()
}

#[test]
fn parallel_tool_calls_all_get_results_under_their_own_ids() {
    let fixture = fixture("ds-parallel-tools");
    seeded_run(&fixture, "run-parallel");
    let (status, response) = fixture.post("run-parallel", &parallel_body());
    assert_eq!(status, 200, "{response}");
    let results = tool_results(&chat_request_body(&fixture));
    assert_eq!(results.len(), 2, "{results:?}");
    assert_eq!(results[0].0, "call-a");
    assert_eq!(results[1].0, "call-b");
    assert!(results[0].1.contains("Denied by user"));
    assert!(results[1].1.contains("denied or failed"));
}

fn reasoning_body() -> Json {
    let reasoning_tool = "FULL_REASONING_WITH_TOOL_CALL";
    let reasoning_plain = "FULL_REASONING_WITHOUT_TOOL_CALL";
    let tool_turn = Json::object(vec![
        ("role", Json::string("assistant")),
        ("content", Json::string("")),
        ("reasoning_content", Json::string(reasoning_tool)),
        (
            "tool_calls",
            Json::Array(vec![tool_call("call-1", "cat notes")]),
        ),
    ]);
    let tool_result = Json::object(vec![
        ("role", Json::string("tool")),
        ("tool_call_id", Json::string("call-1")),
        ("name", Json::string("shell")),
        (
            "content",
            Json::string(format!("{}\nTAIL", "x".repeat(8_000))),
        ),
    ]);
    let plain_turn = Json::object(vec![
        ("role", Json::string("assistant")),
        ("content", Json::string("The notes are plain.")),
        ("reasoning", Json::string(reasoning_plain)),
    ]);
    proxy_body(
        CHAT_MODEL,
        vec![
            message("system", "You are Hutch."),
            message("user", "Inspect the file."),
            tool_turn,
            tool_result,
            plain_turn,
            message("user", "Summarize it."),
        ],
        true,
        false,
    )
}

#[test]
fn reasoning_content_is_replayed_whole_on_tool_and_plain_turns() {
    let fixture = fixture("ds-reasoning");
    seeded_run(&fixture, "run-reasoning");
    let (status, response) = fixture.post("run-reasoning", &reasoning_body());
    assert_eq!(status, 200, "{response}");
    let outbound = chat_request_body(&fixture);
    let messages = outbound
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let assistants: Vec<&Json> = messages
        .iter()
        .filter(|message| message.get("role").and_then(Json::as_str) == Some("assistant"))
        .collect();
    assert_eq!(assistants.len(), 2);
    assert_eq!(
        assistants[0]
            .get("reasoning_content")
            .and_then(Json::as_str),
        Some("FULL_REASONING_WITH_TOOL_CALL")
    );
    assert_eq!(
        assistants[1].get("reasoning").and_then(Json::as_str),
        Some("FULL_REASONING_WITHOUT_TOOL_CALL")
    );
}
