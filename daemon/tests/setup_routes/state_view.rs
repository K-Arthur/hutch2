use hutch_daemon::json::Json;

use crate::harness::{Harness, TOKEN};

#[test]
fn fresh_app_data_reports_an_honest_empty_setup() {
    let harness = Harness::new("setup-state-fresh");
    let view = harness.get("/v1/setup");
    assert_eq!(
        view.get("setup_complete").and_then(Json::as_bool),
        Some(false)
    );
    let provider = view.get("provider").expect("provider");
    assert_eq!(
        provider.get("connected").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(provider.get("provider").and_then(Json::as_str), None);
    assert_eq!(provider.get("model").and_then(Json::as_str), None);
    assert_eq!(provider.get("local").and_then(Json::as_bool), Some(false));
    let workspace = view.get("workspace").expect("workspace");
    assert_eq!(workspace.get("path").and_then(Json::as_str), None);
    assert_eq!(workspace.get("exists").and_then(Json::as_bool), Some(false));
    let default = view.get("default_workspace").expect("default workspace");
    assert!(
        default
            .get("path")
            .and_then(Json::as_str)
            .is_some_and(|path| !path.is_empty())
    );
    let bot = view.get("bot").expect("bot");
    assert_eq!(bot.get("id").and_then(Json::as_str), Some("default"));
    assert_eq!(bot.get("configured").and_then(Json::as_bool), Some(false));
    let engine = view.get("engine").expect("engine");
    assert_eq!(engine.get("state").and_then(Json::as_str), Some("running"));
}

#[test]
fn setup_options_are_served_over_the_live_channel() {
    let harness = Harness::new("setup-options-route");
    let (status, _) = harness.call("GET", "/v1/setup/options", None, "");
    assert_eq!(status, 401);
    let view = harness.get("/v1/setup/options");
    let hosted = view
        .get("hosted")
        .and_then(Json::as_array)
        .expect("hosted list");
    assert!(
        hosted
            .iter()
            .any(|item| { item.get("id").and_then(Json::as_str) == Some("openrouter") })
    );
    let plans = view
        .get("subscriptions")
        .and_then(Json::as_array)
        .expect("subscriptions");
    assert!(plans.iter().any(|item| {
        item.get("id").and_then(Json::as_str) == Some("chatgpt")
            && item.get("method").and_then(Json::as_str) == Some("oauth")
    }));
    let (status, _) = harness.call("POST", "/v1/setup/options", Some(TOKEN), "{}");
    assert_eq!(status, 405);
}
