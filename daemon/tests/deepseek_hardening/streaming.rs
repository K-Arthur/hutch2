use std::sync::Arc;

use hutch_daemon::json::Json;

use crate::harness::*;
use crate::provider_support::*;

const PRIMARY: &str = "deepseek/deepseek-v4.1-flash";

fn endpoint_reply(request: &MockRequest) -> Option<MockResponse> {
    request
        .path
        .contains("/endpoints")
        .then(|| MockResponse::json(endpoints_body("Test", 0.0000001, 0.000001, 0.00000005)))
}

#[test]
fn invalid_streamed_tool_arguments_fail_before_execution() {
    let server = MockServer::start(Arc::new(|request| {
        if let Some(reply) = endpoint_reply(request) {
            return reply;
        }
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or(PRIMARY);
        let tool_delta = Json::object(vec![(
            "tool_calls",
            Json::Array(vec![Json::object(vec![
                ("index", Json::from(0u64)),
                ("id", Json::string("call-1")),
                ("type", Json::string("function")),
                (
                    "function",
                    Json::object(vec![
                        ("name", Json::string("shell")),
                        ("arguments", Json::string("{not-json")),
                    ]),
                ),
            ])]),
        )]);
        MockResponse {
            status: 200,
            body: sse_chunks(&[
                sse_chunk("gen-stream", model, tool_delta, Some("tool_calls")),
                usage_chunk("gen-stream", model, 20, 4, 0),
            ]),
        }
    }));
    let provider = deepseek_provider(server.url(), vec![deepseek_model(PRIMARY)]);
    let router = sticky("openrouter", PRIMARY);
    let fixture = fixture_with_server("ds-invalid-args", provider, router, server);
    seeded_run(&fixture, "run-invalid");
    let body = proxy_body(PRIMARY, vec![message("user", "Call a tool.")], true, true);
    let (status, response) = fixture.post("run-invalid", &body);
    assert_eq!(status, 502, "{response}");
    assert!(response.contains("invalid_tool_arguments"), "{response}");
    let calls = fixture
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .count();
    assert_eq!(calls, 2, "one bounded retry before failing");
}
