#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{ProviderKind, RunRequest, Tier};

use support::*;

#[test]
fn router_lists_configured_models_for_the_proxy() {
    let dir = TestDir::new("models-list");
    let provider = provider_record(
        "anthropic",
        ProviderKind::Anthropic,
        "http://127.0.0.1:1/v1",
        "env:ANTHROPIC_TEST",
        vec![model(
            "claude-cheap",
            Tier::Cheap,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["anthropic"], default_rules(), BTreeMap::new()),
    );
    let router = make_router(
        &dir.app_data(),
        open_store(&dir.app_data()),
        Arc::new(MemoryCredentials::new()),
    );
    let list = router.models_json().expect("models list");
    assert_eq!(list.get("object").and_then(Json::as_str), Some("list"));
    let data = list.get("data").and_then(Json::as_array).expect("data");
    assert!(
        data.iter().any(|item| {
            item.get("id").and_then(Json::as_str) == Some("claude-cheap")
                && item.get("owned_by").and_then(Json::as_str) == Some("anthropic")
                && item.get("object").and_then(Json::as_str) == Some("model")
        }),
        "{list}"
    );
}

#[test]
fn a_missing_provider_key_fails_with_an_actionable_auth_error_and_terminal_run() {
    let dir = TestDir::new("missing-key");
    let provider = provider_record(
        "openai",
        ProviderKind::OpenAi,
        "http://127.0.0.1:1/v1",
        "env:HUTCH_TEST_MISSING_KEY",
        vec![model(
            "gpt-cheap",
            Tier::Balanced,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openai"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let router = make_router(
        &dir.app_data(),
        Arc::clone(&store),
        Arc::new(MemoryCredentials::new()),
    );
    let error = router
        .run_task(RunRequest::new("fail without a key"))
        .expect_err("missing key");
    assert!(
        error.message.starts_with("provider_auth_missing:"),
        "{}",
        error.message
    );
    assert!(
        error
            .message
            .contains("setup connect-key --provider openai"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("POST /v1/setup/provider/key"),
        "{}",
        error.message
    );
    let runs = store.runs_page(None, 10).expect("runs");
    assert_eq!(runs.len(), 1);
    let detail = store.run(&runs[0].run_id).expect("detail").expect("run");
    assert!(detail.run.terminal, "missing auth left a non-terminal run");
    assert_eq!(detail.run.state, "failed");
}
