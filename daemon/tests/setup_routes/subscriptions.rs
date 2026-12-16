use hutch_daemon::json::{self, Json};

use crate::harness::{Harness, TOKEN};

fn body(text: &str) -> Json {
    json::parse(text).expect("JSON body")
}

fn code(text: &str) -> String {
    let value = body(text);
    value
        .get("code")
        .or_else(|| value.get("error").and_then(|error| error.get("code")))
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

#[test]
fn the_catalog_offers_chatgpt_and_plan_keys_and_states_why_claude_is_off() {
    let harness = Harness::new("subs-catalog");
    let (status, _) = harness.call("GET", "/v1/setup/subscriptions", None, "");
    assert_eq!(status, 401);
    let (status, text) = harness.call("GET", "/v1/setup/subscriptions", Some(TOKEN), "");
    assert_eq!(status, 200, "{text}");
    let view = body(&text);
    let items = view
        .get("subscriptions")
        .and_then(Json::as_array)
        .expect("list");
    let method = |id: &str| {
        items
            .iter()
            .find(|item| item.get("id").and_then(Json::as_str) == Some(id))
            .and_then(|item| item.get("method").and_then(Json::as_str))
            .map(str::to_string)
    };
    assert_eq!(method("chatgpt").as_deref(), Some("oauth"));
    assert_eq!(method("opencode-go").as_deref(), Some("plan_key"));
    assert_eq!(method("commandcode").as_deref(), Some("plan_key"));
    assert_eq!(method("claude").as_deref(), Some("prohibited"));

    let (status, text) = harness.call("GET", "/v1/setup/subscriptions/claude", Some(TOKEN), "");
    assert_eq!(status, 200);
    assert!(
        body(&text)
            .get("reason")
            .and_then(Json::as_str)
            .expect("reason")
            .contains("Anthropic")
    );
    let (status, text) = harness.call(
        "POST",
        "/v1/setup/subscriptions/claude/sign-in",
        Some(TOKEN),
        "{}",
    );
    assert_eq!(status, 403);
    assert_eq!(code(&text), "route_prohibited");
    let (status, _) = harness.call("GET", "/v1/setup/subscriptions/mystery", Some(TOKEN), "");
    assert_eq!(status, 404);
}

#[test]
fn a_chatgpt_sign_in_can_be_started_watched_and_cancelled() {
    let harness = Harness::new("subs-signin");
    let (status, text) = harness.call(
        "POST",
        "/v1/setup/subscriptions/chatgpt/sign-in",
        Some(TOKEN),
        r#"{"surprise":true}"#,
    );
    assert_eq!(status, 400, "{text}");
    let (status, text) = harness.call(
        "POST",
        "/v1/setup/subscriptions/chatgpt/sign-in",
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 200, "{text}");
    let attempt = body(&text);
    assert_eq!(
        attempt.get("status").and_then(Json::as_str),
        Some("pending")
    );
    let url = attempt
        .get("authorize_url")
        .and_then(Json::as_str)
        .expect("url");
    assert!(url.starts_with("https://auth.openai.com/api/accounts/authorize?"));
    assert!(!url.contains(TOKEN));

    let (_, text) = harness.call("GET", "/v1/setup/subscriptions/chatgpt", Some(TOKEN), "");
    let view = body(&text);
    let sign_in = view.get("sign_in").expect("attempt shown");
    assert_eq!(
        sign_in.get("status").and_then(Json::as_str),
        Some("pending")
    );
    assert_eq!(
        view.get("status")
            .and_then(|status| status.get("signed_in"))
            .and_then(Json::as_bool),
        Some(false)
    );

    cancel_and_confirm(&harness);
}

fn cancel_and_confirm(harness: &Harness) {
    let (status, text) = harness.call(
        "DELETE",
        "/v1/setup/subscriptions/chatgpt/sign-in",
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 200);
    assert_eq!(
        body(&text).get("cancelled").and_then(Json::as_bool),
        Some(true)
    );
    let (_, text) = harness.call("GET", "/v1/setup/subscriptions/chatgpt", Some(TOKEN), "");
    let view = body(&text);
    let sign_in = view.get("sign_in").expect("attempt");
    assert_eq!(
        sign_in.get("status").and_then(Json::as_str),
        Some("cancelled")
    );
    assert_eq!(sign_in.get("authorize_url"), Some(&Json::Null));
}

#[test]
fn plan_key_routes_validate_input_before_calling_out() {
    let harness = Harness::new("subs-keys");
    let (status, text) = harness.call(
        "POST",
        "/v1/setup/subscriptions/opencode-go/key",
        Some(TOKEN),
        r#"{"key":"two words"}"#,
    );
    assert_eq!(status, 400, "{text}");
    assert_eq!(code(&text), "invalid_key");
    let (status, _) = harness.call(
        "POST",
        "/v1/setup/subscriptions/chatgpt/key",
        Some(TOKEN),
        r#"{"key":"x"}"#,
    );
    assert_eq!(status, 405);
    let (status, _) = harness.call(
        "POST",
        "/v1/setup/subscriptions/commandcode/sign-in",
        Some(TOKEN),
        "{}",
    );
    assert_eq!(status, 405);
}
