use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::subscription::plan_key;

use crate::fake::World;
use crate::support::{MockResponse, MockServer};

const GOOD: &str = "plan-key-good";

fn plans() -> MockServer {
    MockServer::start(Arc::new(|request| {
        let authorized = request.header("Authorization") == Some(&format!("Bearer {GOOD}"));
        let entitlement = Json::object(vec![
            ("type", Json::string("error")),
            (
                "error",
                Json::object(vec![
                    ("type", Json::string("EntitlementError")),
                    (
                        "message",
                        Json::string("OpenCode Go subscription required."),
                    ),
                ]),
            ),
        ]);
        if !authorized {
            return MockResponse::status(403, entitlement);
        }
        match request.path.as_str() {
            "/opencode/v1/usage" => MockResponse::json(Json::object(vec![(
                "usage",
                Json::object(vec![(
                    "rolling",
                    Json::object(vec![
                        ("status", Json::string("ok")),
                        ("percent", Json::from(30u64)),
                    ]),
                )]),
            )])),
            "/opencode/v1/models" | "/cmd/models" => MockResponse::json(Json::object(vec![(
                "data",
                Json::array(vec![Json::object(vec![("id", Json::string("kimi-test"))])]),
            )])),
            "/opencode/openai/v1/chat/completions" | "/cmd/chat/completions" => {
                MockResponse::json(Json::object(vec![(
                    "choices",
                    Json::array(vec![Json::object(vec![(
                        "message",
                        Json::object(vec![("content", Json::string("ready"))]),
                    )])]),
                )]))
            }
            _ => MockResponse::status(404, Json::object(Vec::new())),
        }
    }))
}

fn world(name: &str, server: &MockServer) -> World {
    let mut world = World::new(name);
    world.deps.plan_bases = vec![
        (
            "opencode-go".to_string(),
            format!("{}/opencode", server.url()),
        ),
        ("commandcode".to_string(), format!("{}/cmd", server.url())),
    ];
    world
}

#[test]
fn an_opencode_go_key_is_checked_against_the_plan_before_it_is_kept() {
    let server = plans();
    let world = world("plan-opencode", &server);
    let provider = plan_key::provider("opencode-go").expect("opencode");
    let refused = plan_key::connect(
        &world.app_data(),
        &world.deps,
        &provider,
        "plan-key-without-go",
    )
    .expect_err("no plan");
    assert_eq!((refused.code, refused.status), ("plan_not_eligible", 403));
    assert!(refused.message.contains("EntitlementError"));
    assert!(!world.credentials.contains_secret("plan-key-without-go"));

    let models =
        plan_key::connect(&world.app_data(), &world.deps, &provider, GOOD).expect("connect");
    assert_eq!(models, vec!["kimi-test".to_string()]);
    assert!(world.credentials.contains_secret(GOOD));
    let usage = plan_key::usage(&world.deps, &provider, GOOD)
        .expect("usage")
        .expect("windows");
    assert!(usage.get("rolling").is_some());
    assert_eq!(
        plan_key::test(&world.deps, &provider, GOOD, "kimi-test").expect("test"),
        "ready"
    );
    let call = server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat call");
    assert!(
        call.header("User-Agent")
            .expect("agent")
            .starts_with("Hutch/")
    );
    assert_eq!(call.header("x-opencode-session"), Some("test-session"));

    let record = std::fs::read_to_string(world.app_data().join("subscriptions/opencode-go.json"))
        .expect("record");
    assert!(!record.contains(GOOD));
    assert!(plan_key::disconnect(&world.app_data(), &world.deps, &provider).expect("disconnect"));
    assert!(!world.credentials.contains_secret(GOOD));
    let status = plan_key::status(&world.app_data(), &world.deps, &provider).expect("status");
    assert!(!status.connected && status.disconnected_at.is_some());
}

#[test]
fn a_command_code_key_without_api_access_is_refused() {
    let server = plans();
    let world = world("plan-commandcode", &server);
    let provider = plan_key::provider("commandcode").expect("commandcode");
    let refused = plan_key::connect(&world.app_data(), &world.deps, &provider, "go-plan-key")
        .expect_err("go plan");
    assert_eq!(refused.code, "plan_not_eligible");
    assert!(refused.message.contains("Go plan has no API access"));
    let bad = plan_key::connect(&world.app_data(), &world.deps, &provider, "two words")
        .expect_err("malformed");
    assert_eq!(bad.code, "invalid_key");
    plan_key::connect(&world.app_data(), &world.deps, &provider, GOOD).expect("connect");
    let call = server.requests().into_iter().last().expect("call");
    assert_eq!(call.header("x-opencode-session"), None);
    assert!(world.credentials.contains_secret(GOOD));
}

#[test]
fn verifying_a_plan_key_does_not_store_it_until_keep() {
    let server = plans();
    let world = world("plan-verify", &server);
    let provider = plan_key::provider("opencode-go").expect("opencode");
    let (key, models) = plan_key::verify(&world.deps, &provider, GOOD).expect("verify");
    assert_eq!(key, GOOD);
    assert_eq!(models, vec!["kimi-test".to_string()]);
    assert!(!world.credentials.contains_secret(GOOD));
    plan_key::keep(&world.app_data(), &world.deps, &provider, &key).expect("keep");
    assert!(world.credentials.contains_secret(GOOD));
    assert_eq!(
        plan_key::credential_ref(&provider),
        hutch_daemon::setup::catalog::key_ref_for("opencode-go")
    );
    let record = std::fs::read_to_string(world.app_data().join("subscriptions/opencode-go.json"))
        .expect("record");
    assert!(record.contains(&plan_key::credential_ref(&provider)));
    assert!(!record.contains(GOOD));
}
