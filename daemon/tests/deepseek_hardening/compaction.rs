use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::types::*;

use crate::harness::*;
use crate::provider_support::*;

const CHAT_MODEL: &str = "deepseek/deepseek-v4.1-flash";

fn chat_bodies(fixture: &Fixture) -> Vec<Json> {
    fixture
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .map(|request| request_body(&request))
        .collect()
}

fn compaction_history(exchanges: usize) -> Vec<Json> {
    let mut messages = vec![
        message("system", "You are Hutch."),
        message("user", "TASK: finish the long coding run."),
    ];
    for index in 0..exchanges {
        messages.push(compaction_assistant(index));
        messages.push(compaction_tool(index));
    }
    messages
}

fn compaction_assistant(index: usize) -> Json {
    Json::object(vec![
        ("role", Json::string("assistant")),
        ("content", Json::string(format!("STEP-{index} plan"))),
        (
            "reasoning_content",
            Json::string(format!("REASONING-{index}-{}", "r".repeat(1500))),
        ),
        (
            "tool_calls",
            Json::Array(vec![Json::object(vec![
                ("id", Json::string(format!("call-{index}"))),
                ("type", Json::string("function")),
                (
                    "function",
                    Json::object(vec![
                        ("name", Json::string("shell")),
                        ("arguments", Json::string(r#"{"command":"echo step"}"#)),
                    ]),
                ),
            ])]),
        ),
    ])
}

fn compaction_tool(index: usize) -> Json {
    Json::object(vec![
        ("role", Json::string("tool")),
        ("tool_call_id", Json::string(format!("call-{index}"))),
        ("name", Json::string("shell")),
        (
            "content",
            Json::string(format!("OUTPUT-{index}-{}", "x".repeat(900))),
        ),
    ])
}

fn compaction_server(summary: &'static str) -> MockServer {
    MockServer::start(Arc::new(move |request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Test", 0.0000001, 0.000001, 0.00000005));
        }
        let body = request.json();
        let text = body.to_string();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or(CHAT_MODEL);
        let condense = text.contains("You condense older middle turns");
        let content = if condense { summary } else { "DONE" };
        let mut reply = json_chat_reply(
            if condense { "gen-condense" } else { "gen-main" },
            model,
            content,
            if condense { 20 } else { 5 },
        );
        if let Json::Object(entries) = &mut reply {
            entries.push(("provider".to_string(), Json::string("Test")));
        }
        MockResponse::json(reply)
    }))
}

fn compaction_fixture(name: &str, summary: &'static str) -> Fixture {
    let server = compaction_server(summary);
    let model = model_record(
        CHAT_MODEL,
        Tier::Balanced,
        4_000,
        8_192,
        &["tools", "structured_outputs", "reasoning"],
        &["openrouter_tools"],
    );
    let cheap = model_record(
        "cheap-model",
        Tier::Cheap,
        4_000,
        8_192,
        &["tools", "structured_outputs", "reasoning"],
        &["openrouter_tools"],
    );
    let provider = deepseek_provider(server.url(), vec![model, cheap]);
    fixture_with_server(name, provider, sticky("openrouter", CHAT_MODEL), server)
}

fn assert_compaction_completed(fixture: &Fixture) {
    let records = fixture.records();
    let condense = records
        .iter()
        .find(|record| {
            record.get("type").and_then(Json::as_str) == Some("context.condense")
                && record
                    .get("payload")
                    .and_then(|payload| payload.get("event"))
                    .and_then(Json::as_str)
                    == Some("context.condense")
        })
        .expect("context.condense record");
    let payload = condense.get("payload").expect("payload");
    assert_eq!(
        payload
            .get("threshold")
            .and_then(|threshold| threshold.get("threshold_tokens"))
            .and_then(Json::as_u64),
        Some(2_800)
    );
    assert!(
        payload
            .get("chunks")
            .and_then(Json::as_u64)
            .is_some_and(|chunks| chunks > 0)
    );
    let main = chat_bodies(fixture)
        .into_iter()
        .find(|body| !body.to_string().contains("You condense older middle turns"))
        .expect("main request");
    assert!(main.to_string().contains("[context summary]"));
    assert!(
        !records.iter().any(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("event"))
                .and_then(Json::as_str)
                == Some("context.condense.blocked")
        }),
        "compaction must complete without a blocked or context-limit death"
    );
}

#[test]
fn long_deepseek_run_compacts_before_the_context_limit() {
    let summary = "Goal: finish the long run\nProgress: compacted\nRemaining work: done\nOpen approvals: none\nCritical files: none\nFailing tests: none";
    let fixture = compaction_fixture("ds-long-compaction", summary);
    seeded_run(&fixture, "run-long");
    let body = proxy_body(CHAT_MODEL, compaction_history(30), true, false);
    let (status, response) = fixture.post("run-long", &body);
    assert_eq!(status, 200, "{response}");
    assert_compaction_completed(&fixture);
}
