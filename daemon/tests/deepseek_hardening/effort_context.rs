use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::RunRequest;
use hutch_daemon::provider::types::*;

use crate::harness::*;
use crate::provider_support::*;

const CHAT_MODEL: &str = "deepseek/deepseek-v4.1-flash";

fn effort_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Test", 0.0000001, 0.000001, 0.00000005));
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or(CHAT_MODEL);
        MockResponse::json(json_chat_reply("gen-effort", model, "DONE", 5))
    }))
}

fn fixture(name: &str) -> Fixture {
    let server = effort_server();
    let provider = deepseek_provider(server.url(), vec![deepseek_model(CHAT_MODEL)]);
    fixture_with_server(name, provider, sticky("openrouter", CHAT_MODEL), server)
}

fn chat_bodies(fixture: &Fixture) -> Vec<Json> {
    fixture
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .map(|request| request_body(&request))
        .collect()
}

fn effort_of(body: &Json) -> Option<&str> {
    body.get("reasoning")
        .and_then(|reasoning| reasoning.get("effort"))
        .and_then(Json::as_str)
}

fn direct_request(difficulty: Difficulty, tools: bool) -> RunRequest {
    let mut request = RunRequest::new("do the work");
    request.difficulty = difficulty;
    request.needs.tools = tools;
    request
}

#[test]
fn direct_effort_and_budget_follow_turn_class() {
    let fixture = fixture("ds-direct-effort");
    let router = make_router(
        &fixture.app_data,
        Arc::clone(&fixture.store),
        Arc::clone(&fixture.credentials),
    );
    let hard = router
        .run_task(direct_request(Difficulty::Hard, true))
        .expect("hard run")
        .to_json();
    let trivial = router
        .run_task(direct_request(Difficulty::Trivial, false))
        .expect("trivial run")
        .to_json();
    let bodies = chat_bodies(&fixture);
    assert_eq!(bodies.len(), 2);
    assert_eq!(effort_of(&bodies[0]), Some("high"));
    assert_eq!(effort_of(&bodies[1]), Some("low"));
    assert!(
        bodies[0]
            .get("max_tokens")
            .and_then(Json::as_u64)
            .is_some_and(|value| value > 256)
    );
    assert!(
        bodies[1]
            .get("max_tokens")
            .and_then(Json::as_u64)
            .is_some_and(
                |value| value < bodies[0].get("max_tokens").and_then(Json::as_u64).unwrap()
            )
    );
    for (outcome, expected) in [(&hard, "high"), (&trivial, "low")] {
        let run_id = outcome
            .get("run_id")
            .and_then(Json::as_str)
            .expect("run id");
        let detail = fixture.store.run(run_id).expect("detail").expect("run");
        let decision = detail
            .events
            .iter()
            .find(|event| event.get("type").and_then(Json::as_str) == Some("routing.decision"))
            .and_then(|event| event.get("payload"))
            .expect("decision");
        assert_eq!(
            decision.get("reasoning_effort").and_then(Json::as_str),
            Some(expected)
        );
    }
}

#[test]
fn proxy_effort_is_high_for_judged_work_and_low_on_tool_followups() {
    let fixture = fixture("ds-proxy-effort");
    seeded_run(&fixture, "run-effort");
    let judged = proxy_body(
        CHAT_MODEL,
        vec![message("user", "Fix the failing test.")],
        true,
        false,
    );
    let (status, response) = fixture.post("run-effort", &judged);
    assert_eq!(status, 200, "{response}");
    let followup = proxy_body(
        CHAT_MODEL,
        vec![
            message("user", "Fix the failing test."),
            message("tool", "{\"output\":\"ok\"}"),
        ],
        true,
        false,
    );
    let (status, response) = fixture.post("run-effort", &followup);
    assert_eq!(status, 200, "{response}");
    let bodies = chat_bodies(&fixture);
    assert_eq!(bodies.len(), 2);
    assert_eq!(effort_of(&bodies[0]), Some("high"));
    assert_eq!(effort_of(&bodies[1]), Some("low"));
    assert!(
        bodies[0]
            .get("max_tokens")
            .and_then(Json::as_u64)
            .is_some_and(|value| value > 256)
    );
}
