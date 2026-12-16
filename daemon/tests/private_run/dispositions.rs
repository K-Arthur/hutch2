use std::sync::Arc;

use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::{Router, RunRequest, SystemHttp};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use crate::harness::Harness;
use crate::provider::MemoryCredentials;
use crate::support::{FAKE_ACP, TestDir};

#[test]
fn a_direct_provider_run_refuses_private_instead_of_saving_it() {
    let dir = TestDir::new("private-refuse-direct");
    let app_data = dir.app_data();
    let store = Arc::new(Store::open(paths::transcript_path(&app_data)).expect("store"));
    let router = Router::new(
        app_data.clone(),
        store,
        Arc::new(SystemHttp),
        Arc::new(MemoryCredentials::new()),
    );
    let mut request = RunRequest::new("direct private attempt");
    request.private = true;
    let error = router.run_task(request).expect_err("a direct private run");
    assert!(
        error.message.contains("private_not_supported"),
        "{}",
        error.message
    );
}

#[test]
fn the_coding_lane_refuses_a_private_flag_with_a_named_error() {
    let harness = Harness::new("private-refuse-coding", FAKE_ACP);
    let (status, problem) = harness.post(
        "/v1/coding/runs",
        Some("coding-key-0001"),
        r#"{"prompt":"x","bot_id":"default","chat_id":"chat-1","private":true}"#,
    );
    assert_eq!(status, 400, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("private_not_supported")
    );
}

#[test]
fn a_webhook_trigger_refuses_a_private_flag_with_a_named_error() {
    let harness = Harness::new("private-refuse-webhook", FAKE_ACP);
    let (status, problem) = harness.post(
        "/v1/triggers/webhook/private",
        None,
        r#"{"private":true,"event":"x"}"#,
    );
    assert_eq!(status, 400, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("private_not_supported")
    );
}

#[test]
fn config_surfaces_refuse_a_private_key_instead_of_ignoring_it() {
    let dir = TestDir::new("private-config");
    let app_data = dir.app_data();
    let channel = json::parse(r#"{"version":1,"private":true}"#).expect("json");
    let error = hutch_daemon::channels::config::parse_config(&channel)
        .expect_err("a private key in channel config");
    assert!(
        error.contains("unknown channel config field private"),
        "{error}"
    );
    let bot = json::parse(r#"{"id":"bot-a","private":true}"#).expect("json");
    let error = hutch_daemon::bots::create_from_json(&app_data, &bot)
        .expect_err("a private key in bot config");
    assert_eq!(error.code, "invalid_bot");
    assert!(
        error.message.contains("unknown field private"),
        "{}",
        error.message
    );
}
