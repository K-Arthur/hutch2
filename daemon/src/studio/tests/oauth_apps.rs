//! OAuth app credentials and account disconnect, against the recording transport.

use crate::json::{self, Json};
use crate::studio::oauth;
use crate::studio::tests::oauth::{app, approve, begin, query_of, text, wait_for, youtube_replies};
use crate::studio::tests::{Reply, shared_context};

#[test]
fn oauth_apps_are_masked_validated_and_removable() {
    let ctx = shared_context("oauth-apps", vec![]);
    let saved = oauth::put_app(&ctx.service, "tiktok", &app("awclient1234567")).expect("save");
    assert_eq!(text(&saved, "client_id_masked"), "awcl…4567");
    assert!(!saved.to_string().contains("client-secret-value"));
    let listed = oauth::list_apps(&ctx.service).expect("list");
    let configured: Vec<bool> = listed
        .get("apps")
        .and_then(Json::as_array)
        .expect("apps")
        .iter()
        .map(|entry| {
            entry
                .get("configured")
                .and_then(Json::as_bool)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(configured, [false, false, true]);
    let bad = Json::object(vec![
        ("client_id", Json::string("x")),
        ("client_secret", Json::string("y")),
    ]);
    assert_eq!(
        oauth::put_app(&ctx.service, "tiktok", &bad)
            .expect_err("short")
            .1,
        "invalid_oauth_app"
    );
    let port = Json::object(vec![("redirect_port", Json::from(80u64))]);
    assert_eq!(
        oauth::put_app(&ctx.service, "tiktok", &port)
            .expect_err("port")
            .1,
        "invalid_redirect_port"
    );
    oauth::remove_app(&ctx.service, "tiktok").expect("remove");
    assert_eq!(
        oauth::remove_app(&ctx.service, "tiktok")
            .expect_err("gone")
            .1,
        "oauth_app_not_found"
    );
    let _ = json::parse("{}");
}

#[test]
fn disconnect_revokes_at_the_provider_then_removes_the_account_and_its_tokens() {
    let mut replies = youtube_replies();
    replies.push(Reply::ok("{}"));
    let ctx = shared_context("oauth-disconnect", replies);
    let started = begin(&ctx, "youtube");
    let state = query_of(&text(&started, "authorize_url"), "state");
    approve(
        &text(&started, "redirect_uri"),
        &format!("code=c&state={state}"),
    );
    wait_for(&ctx, &text(&started, "attempt_id"), "connected");
    let result = crate::studio::accounts::disconnect_account(&ctx.service, "yt_ucabc123")
        .expect("disconnect");
    let revoke = result.get("revoke").expect("revoke outcome");
    assert_eq!(revoke.get("revoked").and_then(Json::as_bool), Some(true));
    assert_eq!(
        result.get("token_removed").and_then(Json::as_bool),
        Some(true)
    );
    assert!(
        ctx.transport
            .recorded()
            .last()
            .expect("revoke call")
            .url
            .contains("oauth2.googleapis.com/revoke")
    );
    assert!(
        ctx.credentials
            .stored("keychain:hutch/youtube/yt_ucabc123")
            .is_none()
    );
    assert!(
        crate::studio::accounts::list_accounts(&ctx.service)
            .expect("accounts")
            .is_empty()
    );
}

#[test]
fn disconnect_still_removes_the_account_when_the_provider_refuses_the_revoke() {
    let mut replies = youtube_replies();
    replies.push(Reply::status(500, "provider down"));
    let ctx = shared_context("oauth-disconnect-fail", replies);
    let started = begin(&ctx, "youtube");
    let state = query_of(&text(&started, "authorize_url"), "state");
    approve(
        &text(&started, "redirect_uri"),
        &format!("code=c&state={state}"),
    );
    wait_for(&ctx, &text(&started, "attempt_id"), "connected");
    let result = crate::studio::accounts::disconnect_account(&ctx.service, "yt_ucabc123")
        .expect("disconnect");
    let revoke = result.get("revoke").expect("revoke outcome");
    assert_eq!(revoke.get("revoked").and_then(Json::as_bool), Some(false));
    assert!(text(revoke, "error").contains("500"), "{revoke}");
    assert!(
        ctx.credentials
            .stored("keychain:hutch/youtube/yt_ucabc123")
            .is_none()
    );
}
