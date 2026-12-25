//! Secret scrubbing and backoff guarantees for the publishing engine.

use crate::json::Json;
use crate::studio::accounts;
use crate::studio::publish::backoff_seconds;
use crate::studio::tests::{Reply, connect_youtube, context, plan_json, ready_short};

#[test]
fn adapter_failure_scrubs_token_from_error_plan_and_log() {
    let token = "super-secret-access-token";
    let refresh = "super-secret-refresh-token";
    let ctx = context(
        "scrub-failure",
        vec![Reply::status(
            500,
            format!(r#"{{"error":"echo {token} {refresh}"}}"#),
        )],
    );
    connect_youtube(&ctx, token, refresh);
    let (plan_id, item_id) = ready_short(&ctx, "youtube_short", "direct", Some("acct_yt_1"));
    let error = ctx
        .service
        .publish_item(&plan_id, &item_id, &Json::object(vec![]))
        .expect_err("adapter failure");
    assert!(error.2.contains("[redacted]"), "{}", error.2);
    assert!(!error.2.contains(token), "{}", error.2);
    assert!(!error.2.contains(refresh), "{}", error.2);
    let plan = plan_json(&ctx, &plan_id);
    let item = plan
        .get("items")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .expect("item");
    let last_error = item
        .get("provider")
        .and_then(|p| p.get("last_error"))
        .expect("last_error");
    let message = last_error
        .get("message")
        .and_then(Json::as_str)
        .unwrap_or("");
    assert!(message.contains("[redacted]"), "{message}");
    assert!(!message.contains(token), "{message}");
    assert_eq!(
        last_error.get("code").and_then(Json::as_str),
        Some("provider_unavailable")
    );
    assert_eq!(
        last_error.get("retryable").and_then(Json::as_bool),
        Some(true)
    );
    assert_files_scrubbed(&ctx, &plan_id, token, refresh);
}

fn assert_files_scrubbed(
    ctx: &crate::studio::tests::TestContext,
    plan_id: &str,
    token: &str,
    refresh: &str,
) {
    let studio = ctx.app_data.join("studio");
    let account_text = std::fs::read_to_string(studio.join("accounts.json")).expect("accounts");
    let plan_text = std::fs::read_to_string(studio.join("plans").join(format!("{plan_id}.json")))
        .expect("plan file");
    let log_text =
        std::fs::read_to_string(ctx.app_data.join("logs").join("studio.log")).unwrap_or_default();
    for text in [&account_text, &plan_text, &log_text] {
        assert!(!text.contains(token), "token leaked into file: {text}");
        assert!(!text.contains(refresh), "refresh leaked into file: {text}");
    }
    assert_eq!(
        ctx.service.scrub_text(&format!("before {token} after")),
        "before [redacted] after"
    );
}

#[test]
fn auth_failure_marks_account_reauth_required_without_leaking_token() {
    let token = "auth-secret-token-value";
    let ctx = context(
        "scrub-auth",
        vec![Reply::status(401, format!(r#"{{"error":"bad {token}"}}"#))],
    );
    connect_youtube(&ctx, token, "auth-secret-refresh");
    let (plan_id, item_id) = ready_short(&ctx, "youtube_short", "direct", Some("acct_yt_1"));
    let error = ctx
        .service
        .publish_item(&plan_id, &item_id, &Json::object(vec![]))
        .expect_err("auth failure");
    assert_eq!(error.0, 401);
    assert_eq!(error.1, "reauth_required");
    assert!(!error.2.contains(token), "{}", error.2);
    let accounts = accounts::list_accounts(&ctx.service).expect("accounts");
    assert_eq!(accounts.len(), 1);
    assert_eq!(
        accounts[0].get("expiry_state").and_then(Json::as_str),
        Some("reauth_required")
    );
    let plan = plan_json(&ctx, &plan_id);
    let text = plan.to_string();
    assert!(!text.contains(token), "{text}");
    assert!(text.contains("[redacted]"), "{text}");
}

#[test]
fn backoff_doubles_caps_and_respects_retry_after() {
    assert_eq!(backoff_seconds(1, None), 30);
    assert_eq!(backoff_seconds(2, None), 60);
    assert_eq!(backoff_seconds(3, None), 120);
    assert_eq!(backoff_seconds(8, None), 3600);
    assert_eq!(backoff_seconds(20, None), 3600);
    assert_eq!(backoff_seconds(1, Some(120)), 120);
    assert_eq!(backoff_seconds(1, Some(100_000)), 86_400);
}
