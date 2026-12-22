use std::sync::Arc;

use hutch_daemon::json::Json;

use hutch_daemon::provider::{ProviderKind, RunRequest};

use crate::harness::*;
use crate::provider_support::*;

const MODEL: &str = "deepseek-v4.1-flash";

fn session_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or(MODEL);
        MockResponse::json(json_chat_reply("gen-session", model, "DONE", 5))
    }))
}

fn plan_provider(provider_id: &str, url: &str) -> hutch_daemon::provider::ProviderRecord {
    provider_record(
        provider_id,
        ProviderKind::Other,
        &format!("{url}/v1"),
        SECRET_REF,
        vec![model_record(
            MODEL,
            hutch_daemon::provider::Tier::Cheap,
            100_000,
            8_192,
            &["tools"],
            &["openai_functions"],
        )],
    )
}

fn plan_fixture(name: &str, provider_id: &str) -> Fixture {
    let server = session_server();
    let provider = plan_provider(provider_id, server.url());
    fixture_with_server(name, provider, sticky(provider_id, MODEL), server)
}

fn chat_requests(fixture: &Fixture) -> Vec<MockRequest> {
    fixture
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .collect()
}

#[test]
fn direct_plan_routes_send_identity_headers_stable_per_run_and_distinct_across_runs() {
    for (provider_id, header_name) in [
        ("opencode-go", "x-opencode-session"),
        ("commandcode", "CommandCode-Session-Id"),
    ] {
        let fixture = plan_fixture(&format!("ds-direct-session-{provider_id}"), provider_id);
        let router = make_router(
            &fixture.app_data,
            Arc::clone(&fixture.store),
            Arc::clone(&fixture.credentials),
        );
        router
            .run_task(RunRequest::new("first conversation"))
            .expect("first run");
        router
            .run_task(RunRequest::new("second conversation"))
            .expect("second run");
        let requests = chat_requests(&fixture);
        assert_eq!(requests.len(), 2, "{provider_id}");
        let first = header(&requests[0], header_name).expect("first session header");
        let second = header(&requests[1], header_name).expect("second session header");
        assert!(first.starts_with("ses_hutch_"), "{provider_id}: {first}");
        assert_ne!(first, second, "{provider_id}: conversations must differ");
        for request in &requests {
            let agent = header(request, "user-agent").expect("user agent");
            assert!(
                agent.starts_with("Hutch/"),
                "{provider_id}: generic agent {agent}"
            );
        }
        if provider_id == "opencode-go" {
            assert_eq!(header(&requests[0], "CommandCode-Session-Id"), None);
        } else {
            assert_eq!(header(&requests[0], "x-opencode-session"), None);
        }
    }
}

#[test]
fn proxy_session_is_stable_within_a_conversation_and_distinct_across_them() {
    let fixture = plan_fixture("ds-proxy-session-opencode", "opencode-go");
    seeded_run(&fixture, "run-chat-1");
    let body = proxy_body(
        MODEL,
        vec![message("user", "Continue the conversation.")],
        true,
        false,
    );
    assert_eq!(
        fixture.post_conversation("run-chat-1", "chat-1", &body).0,
        200
    );
    assert_eq!(
        fixture.post_conversation("run-chat-1", "chat-1", &body).0,
        200
    );
    seeded_run(&fixture, "run-chat-1-again");
    assert_eq!(
        fixture
            .post_conversation("run-chat-1-again", "chat-1", &body)
            .0,
        200
    );
    seeded_run(&fixture, "run-chat-2");
    assert_eq!(
        fixture.post_conversation("run-chat-2", "chat-2", &body).0,
        200
    );
    let requests = chat_requests(&fixture);
    assert_eq!(requests.len(), 4);
    let sessions: Vec<&str> = requests
        .iter()
        .map(|request| header(request, "x-opencode-session").expect("session"))
        .collect();
    assert_eq!(sessions[0], sessions[1]);
    assert_eq!(sessions[0], sessions[2], "same conversation, new run");
    assert_ne!(sessions[0], sessions[3], "different conversation");
    for request in &requests {
        assert!(header(request, "user-agent").is_some_and(|value| value.starts_with("Hutch/")));
    }
}

#[test]
fn proxy_command_code_route_sends_command_code_session_and_user_agent() {
    let fixture = plan_fixture("ds-proxy-session-commandcode", "commandcode");
    seeded_run(&fixture, "run-cmd");
    let body = proxy_body(
        MODEL,
        vec![message("user", "Continue the Command Code conversation.")],
        true,
        false,
    );
    let (status, response) = fixture.post_conversation("run-cmd", "cmd-chat", &body);
    assert_eq!(status, 200, "{response}");
    let request = chat_requests(&fixture).remove(0);
    assert!(
        header(&request, "CommandCode-Session-Id")
            .is_some_and(|value| value.starts_with("ses_hutch_"))
    );
    assert_eq!(header(&request, "x-opencode-session"), None);
    assert!(header(&request, "user-agent").is_some_and(|value| value.starts_with("Hutch/")));
}
