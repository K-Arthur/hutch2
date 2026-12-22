use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::types::*;

use crate::harness::*;
use crate::provider_support::*;

const PRIMARY: &str = "deepseek/deepseek-v4.1-flash";
const FALLBACK: &str = "deepseek/deepseek-v4.1-flash-fallback";

fn chat_reply_with_finish(model: &str, content: &str, completion: u64) -> Json {
    let mut reply = json_chat_reply("gen-silent", model, content, completion);
    let Json::Object(entries) = &mut reply else {
        return reply;
    };
    if let Some((_, Json::Array(choices))) = entries.iter_mut().find(|(key, _)| key == "choices")
        && let Some(Json::Object(choice)) = choices.first_mut()
        && let Some((_, value)) = choice.iter_mut().find(|(key, _)| key == "finish_reason")
    {
        *value = Json::string("stop");
    }
    reply
}

fn endpoint_reply(request: &MockRequest) -> Option<MockResponse> {
    request
        .path
        .contains("/endpoints")
        .then(|| MockResponse::json(endpoints_body("Test", 0.0000001, 0.000001, 0.00000005)))
}

fn fallback_fixture(
    name: &str,
    primary_reply: impl Fn(&str) -> MockResponse + Send + Sync + 'static,
) -> Fixture {
    let server = MockServer::start(Arc::new(move |request| {
        if let Some(reply) = endpoint_reply(request) {
            return reply;
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or(PRIMARY)
            .to_string();
        if model.contains(FALLBACK) {
            return MockResponse::json(json_chat_reply("gen-fallback", &model, "DONE", 5));
        }
        primary_reply(&model)
    }));
    let mut provider = deepseek_provider(
        server.url(),
        vec![deepseek_model(PRIMARY), deepseek_model(FALLBACK)],
    );
    provider.fallbacks = vec![Fallback {
        bot_id: "default".to_string(),
        models: vec![PRIMARY.to_string(), FALLBACK.to_string()],
        triggers: vec![
            "outage".to_string(),
            "rate_limit".to_string(),
            "context_error".to_string(),
        ],
        visible_in_transcript: true,
    }];
    let router = sticky("openrouter", PRIMARY);
    fixture_with_server(name, provider, router, server)
}

#[test]
fn prose_tool_calls_retry_then_fail_over() {
    let fixture = fallback_fixture("ds-prose-failover", |model| {
        MockResponse::json(chat_reply_with_finish(
            model,
            "<tool_call>{\"name\":\"shell\",\"arguments\":{\"command\":\"ls\"}}</tool_call>",
            8,
        ))
    });
    seeded_run(&fixture, "run-prose");
    let body = proxy_body(
        PRIMARY,
        vec![message("user", "List the files.")],
        true,
        false,
    );
    let (status, response) = fixture.post("run-prose", &body);
    assert_eq!(status, 200, "{response}");
    let models: Vec<String> = fixture
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .map(|request| {
            request_body(&request)
                .get("model")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        })
        .collect();
    assert_eq!(models, vec![PRIMARY, PRIMARY, FALLBACK], "{models:?}");
    assert!(fixture.records().iter().any(|record| {
        record.get("type").and_then(Json::as_str) == Some("routing.fallback")
            && record
                .get("payload")
                .and_then(|payload| payload.get("reason"))
                .and_then(Json::as_str)
                .is_some_and(|reason| reason.contains("prose_tool_calls"))
    }));
}

#[test]
fn unfinished_single_sentence_stop_is_retried_and_fails_over() {
    let fixture = fallback_fixture("ds-unfinished", |model| {
        MockResponse::json(chat_reply_with_finish(model, "I'll check the file now.", 6))
    });
    seeded_run(&fixture, "run-unfinished");
    let body = proxy_body(PRIMARY, vec![message("user", "Fix the bug.")], true, false);
    let (status, response) = fixture.post("run-unfinished", &body);
    assert_eq!(status, 200, "{response}");
    let models: Vec<String> = fixture
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .map(|request| {
            request_body(&request)
                .get("model")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        })
        .collect();
    assert_eq!(models, vec![PRIMARY, PRIMARY, FALLBACK], "{models:?}");
}

fn empty_after_tool_fixture() -> Fixture {
    let server = MockServer::start(Arc::new(|request| {
        if let Some(reply) = endpoint_reply(request) {
            return reply;
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("deepseek/deepseek-v4.1-flash");
        MockResponse::json(chat_reply_with_finish(model, "", 0))
    }));
    let provider = provider_record(
        "opencode-go",
        ProviderKind::Other,
        &format!("{}/v1", server.url()),
        SECRET_REF,
        vec![model_record(
            "deepseek-v4.1-flash",
            Tier::Cheap,
            1_048_576,
            8_192,
            &["tools"],
            &["openai_functions"],
        )],
    );
    let router = sticky("opencode-go", "deepseek-v4.1-flash");
    fixture_with_server("ds-empty-session", provider, router, server)
}

fn tool_result_body() -> Json {
    proxy_body(
        "deepseek-v4.1-flash",
        vec![
            message("user", "Run the command."),
            message("tool", "{\"output\":\"ok\"}"),
        ],
        true,
        false,
    )
}

fn chat_sessions(fixture: &Fixture) -> Vec<String> {
    fixture
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .map(|request| {
            header(&request, "x-opencode-session")
                .expect("session header")
                .to_string()
        })
        .collect()
}

#[test]
fn empty_after_tool_result_rotates_the_session_and_fails_closed() {
    let fixture = empty_after_tool_fixture();
    seeded_run(&fixture, "run-empty");
    let body = tool_result_body();
    let (status, response) = fixture.post_conversation("run-empty", "chat-empty", &body);
    assert_eq!(status, 502, "{response}");
    assert!(response.contains("empty_after_tool_result"), "{response}");
    assert!(response.contains("fresh session"), "{response}");
    let sessions = chat_sessions(&fixture);
    assert_eq!(sessions.len(), 2, "{sessions:?}");
    assert_ne!(sessions[0], sessions[1]);
    assert!(sessions[1].contains("fresh1"), "{sessions:?}");
    let (status, _) = fixture.post_conversation("run-empty", "chat-empty", &body);
    assert_eq!(status, 502);
    let third = chat_sessions(&fixture).pop().expect("third session");
    assert!(third.contains("fresh"), "{third}");
    assert_ne!(third, sessions[1]);
}
