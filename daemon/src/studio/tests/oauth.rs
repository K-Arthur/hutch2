//! Loopback sign-in against a mock provider: the browser step is a real
//! request to the real loopback listener; the provider is the recording
//! transport. Real YouTube, Instagram and TikTok credentials are never used.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::studio::oauth;
use crate::studio::tests::{Reply, SharedContext, shared_context};

pub(super) fn app(client_id: &str) -> Json {
    Json::object(vec![
        ("client_id", Json::string(client_id)),
        ("client_secret", Json::string("client-secret-value")),
    ])
}

pub(super) fn query_of(url: &str, key: &str) -> String {
    let query = url.split_once('?').map_or("", |(_, rest)| rest);
    crate::subscription::encoding::parse_query(query)
        .expect("query")
        .into_iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
        .unwrap_or_default()
}

pub(super) fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

/// What the user's browser does after approving: one GET to the redirect.
pub(super) fn approve(redirect_uri: &str, extra: &str) -> String {
    let port: u16 = redirect_uri
        .rsplit(':')
        .next()
        .and_then(|rest| rest.split('/').next())
        .and_then(|port| port.parse().ok())
        .expect("port");
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    write!(
        stream,
        "GET /callback?{extra} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
    )
    .expect("write");
    let mut reply = String::new();
    stream.read_to_string(&mut reply).expect("read");
    reply
}

pub(super) fn wait_for(ctx: &SharedContext, attempt: &str, wanted: &str) -> Json {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let view = oauth::status(&ctx.service, attempt).expect("status");
        if text(&view, "status") == wanted {
            return view;
        }
        assert!(Instant::now() < deadline, "never reached {wanted}: {view}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn begin(ctx: &SharedContext, platform: &str) -> Json {
    oauth::put_app(&ctx.service, platform, &app("client-id-123456")).expect("app");
    oauth::start(&ctx.service, platform, &Json::object(vec![])).expect("start")
}

pub(super) fn account_view(ctx: &SharedContext, id: &str) -> Json {
    crate::studio::accounts::list_accounts(&ctx.service)
        .expect("accounts")
        .into_iter()
        .find(|item| text(item, "account_id") == id)
        .unwrap_or_else(|| panic!("no account {id}"))
}

pub(super) fn youtube_replies() -> Vec<Reply> {
    vec![
        Reply::ok(
            r#"{"access_token":"ya29.access","expires_in":3599,"refresh_token":"1//refresh","scope":"https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly","token_type":"Bearer"}"#,
        ),
        Reply::ok(
            r#"{"items":[{"id":"UCabc123","snippet":{"title":"Studio","customUrl":"@studio"}}]}"#,
        ),
    ]
}

fn assert_youtube_requests(ctx: &SharedContext) {
    let sent = ctx.transport.recorded();
    assert_eq!(sent[0].url, "https://oauth2.googleapis.com/token");
    for part in [
        "code=auth-code-1",
        "grant_type=authorization_code",
        "code_verifier=",
        "client_secret=client-secret-value",
    ] {
        assert!(
            sent[0].body.contains(part),
            "{part} missing in {}",
            sent[0].body
        );
    }
    assert!(
        sent[1]
            .url
            .starts_with("https://www.googleapis.com/youtube/v3/channels")
    );
    assert!(
        sent[1]
            .headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer ya29.access")
    );
}

fn assert_tokens_only_in_keychain(ctx: &SharedContext) {
    let stored = ctx
        .credentials
        .stored("keychain:hutch/youtube/yt_ucabc123")
        .expect("tokens");
    assert!(stored.contains("1//refresh") && stored.contains("client-secret-value"));
    let accounts_file =
        std::fs::read_to_string(ctx.app_data.join("studio/accounts.json")).expect("accounts");
    assert!(
        !accounts_file.contains("ya29.access") && !accounts_file.contains("1//refresh"),
        "{accounts_file}"
    );
}

#[test]
fn youtube_sign_in_exchanges_the_code_and_keeps_tokens_in_the_keychain() {
    let ctx = shared_context("oauth-yt", youtube_replies());
    let started = begin(&ctx, "youtube");
    let url = text(&started, "authorize_url");
    assert!(
        url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?client_id=client-id-123456")
    );
    assert_eq!(query_of(&url, "code_challenge_method"), "S256");
    assert_eq!(query_of(&url, "access_type"), "offline");
    assert!(text(&started, "redirect_uri").starts_with("http://127.0.0.1:"));
    let reply = approve(
        &text(&started, "redirect_uri"),
        &format!("code=auth-code-1&state={}", query_of(&url, "state")),
    );
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    let done = wait_for(&ctx, &text(&started, "attempt_id"), "connected");
    assert_eq!(text(&done, "account_id"), "yt_ucabc123");
    assert_eq!(text(&done, "label"), "YouTube · @studio");

    assert_youtube_requests(&ctx);

    let view = account_view(&ctx, "yt_ucabc123");
    assert_eq!(text(&view, "platform"), "youtube");
    assert_eq!(text(&view, "handle"), "@studio");
    assert_eq!(
        view.get("token_present").and_then(Json::as_bool),
        Some(true)
    );
    assert_tokens_only_in_keychain(&ctx);
}

#[test]
fn tiktok_sign_in_uses_client_key_and_the_hex_pkce_challenge() {
    let replies = vec![
        Reply::ok(
            r#"{"access_token":"act.tt","expires_in":86400,"open_id":"open-1","refresh_expires_in":31536000,"refresh_token":"rft.tt","scope":"user.info.basic,video.upload,video.publish","token_type":"Bearer"}"#,
        ),
        Reply::ok(
            r#"{"data":{"user":{"open_id":"open-1","display_name":"Studio Cuts"}},"error":{"code":"ok"}}"#,
        ),
    ];
    let ctx = shared_context("oauth-tt", replies);
    let started = begin(&ctx, "tiktok");
    let url = text(&started, "authorize_url");
    assert!(
        url.starts_with("https://www.tiktok.com/v2/auth/authorize/?client_key=client-id-123456")
    );
    let challenge = query_of(&url, "code_challenge");
    assert_eq!(challenge.len(), 64, "hex sha256: {challenge}");
    assert!(challenge.chars().all(|ch| ch.is_ascii_hexdigit()));
    approve(
        &text(&started, "redirect_uri"),
        &format!("code=tt-code&state={}", query_of(&url, "state")),
    );
    let done = wait_for(&ctx, &text(&started, "attempt_id"), "connected");
    assert_eq!(text(&done, "account_id"), "tt_open-1");
    let sent = ctx.transport.recorded();
    assert_eq!(sent[0].url, "https://open.tiktokapis.com/v2/oauth/token/");
    assert!(
        sent[0].body.contains("client_key=client-id-123456"),
        "{}",
        sent[0].body
    );
    let stored = ctx
        .credentials
        .stored("keychain:hutch/tiktok/tt_open-1")
        .expect("tokens");
    assert!(stored.contains("rft.tt"));
    assert_eq!(
        text(&account_view(&ctx, "tt_open-1"), "handle"),
        "Studio Cuts"
    );
}

#[test]
fn instagram_sign_in_swaps_the_short_token_for_the_long_lived_one() {
    let replies = vec![
        Reply::ok(
            r#"{"access_token":"IGshort","user_id":1784,"permissions":"instagram_business_basic,instagram_business_content_publish"}"#,
        ),
        Reply::ok(r#"{"access_token":"IGlong","token_type":"bearer","expires_in":5184000}"#),
        Reply::ok(r#"{"user_id":"1784","username":"studio"}"#),
    ];
    let ctx = shared_context("oauth-ig", replies);
    let started = begin(&ctx, "instagram");
    let url = text(&started, "authorize_url");
    assert!(!url.contains("code_challenge"), "{url}");
    approve(
        &text(&started, "redirect_uri"),
        &format!("code=ig-code&state={}", query_of(&url, "state")),
    );
    wait_for(&ctx, &text(&started, "attempt_id"), "connected");
    let sent = ctx.transport.recorded();
    assert_eq!(sent[0].url, "https://api.instagram.com/oauth/access_token");
    assert_eq!(sent[1].method, "GET");
    assert!(
        sent[1]
            .url
            .starts_with("https://graph.instagram.com/access_token?grant_type=ig_exchange_token")
    );
    assert!(sent[1].url.contains("access_token=IGshort"));
    let stored = ctx
        .credentials
        .stored("keychain:hutch/instagram/ig_1784")
        .expect("tokens");
    assert!(stored.contains("IGlong") && !stored.contains("IGshort"));
    assert_eq!(text(&account_view(&ctx, "ig_1784"), "handle"), "@studio");
}

#[test]
fn starting_without_an_oauth_app_is_refused_and_a_second_start_must_wait() {
    let ctx = shared_context("oauth-gates", vec![]);
    let err = oauth::start(&ctx.service, "youtube", &Json::object(vec![])).expect_err("no app");
    assert_eq!(err.1, "oauth_app_missing");
    let err = oauth::start(&ctx.service, "x", &Json::object(vec![])).expect_err("unsupported");
    assert_eq!(err.1, "invalid_platform");
    let started = begin(&ctx, "youtube");
    let err = oauth::start(&ctx.service, "youtube", &Json::object(vec![])).expect_err("busy");
    assert_eq!(err.1, "oauth_in_progress");
    let cancelled = oauth::cancel(&ctx.service, &text(&started, "attempt_id")).expect("cancel");
    assert_eq!(text(&cancelled, "status"), "cancelled");
    let port: u16 = text(&started, "redirect_uri")
        .rsplit(':')
        .next()
        .and_then(|r| r.split('/').next())
        .and_then(|p| p.parse().ok())
        .expect("port");
    assert!(
        TcpStream::connect(("127.0.0.1", port)).is_err(),
        "listener must close on cancel"
    );
    assert!(oauth::start(&ctx.service, "youtube", &Json::object(vec![])).is_ok());
}

#[test]
fn reserved_and_malformed_account_ids_are_refused_at_start() {
    let ctx = shared_context("oauth-ids", vec![]);
    oauth::put_app(&ctx.service, "youtube", &app("client-id-123456")).expect("app");
    for id in ["oauth_app", "staging", "bad id"] {
        let body = Json::object(vec![("account_id", Json::string(id))]);
        let err = oauth::start(&ctx.service, "youtube", &body).expect_err(id);
        assert_eq!(err.1, "invalid_field", "{id}");
    }
}

#[test]
fn a_denied_consent_screen_fails_the_attempt_with_the_providers_reason() {
    let ctx = shared_context("oauth-denied", vec![]);
    let started = begin(&ctx, "youtube");
    let state = query_of(&text(&started, "authorize_url"), "state");
    approve(
        &text(&started, "redirect_uri"),
        &format!("error=access_denied&state={state}"),
    );
    let failed = wait_for(&ctx, &text(&started, "attempt_id"), "failed");
    assert_eq!(
        text(failed.get("error").expect("error"), "code"),
        "oauth_denied"
    );
    assert!(
        crate::studio::accounts::list_accounts(&ctx.service)
            .expect("accounts")
            .is_empty()
    );
}

#[test]
fn a_rejected_code_leaves_no_account_and_no_secret_in_the_message() {
    let replies = vec![Reply::status(
        400,
        r#"{"error":"invalid_grant","error_description":"Bad Request"}"#,
    )];
    let ctx = shared_context("oauth-reject", replies);
    let started = begin(&ctx, "youtube");
    let state = query_of(&text(&started, "authorize_url"), "state");
    approve(
        &text(&started, "redirect_uri"),
        &format!("code=used-code&state={state}"),
    );
    let failed = wait_for(&ctx, &text(&started, "attempt_id"), "failed");
    let error = failed.get("error").expect("error");
    assert_eq!(text(error, "code"), "oauth_rejected");
    assert!(
        text(error, "message").contains("invalid_grant")
            || text(error, "message").contains("Bad Request")
    );
    assert!(!failed.to_string().contains("client-secret-value"));
    assert!(
        crate::studio::accounts::list_accounts(&ctx.service)
            .expect("accounts")
            .is_empty()
    );
}

#[test]
fn approval_without_the_publish_scope_is_refused() {
    let replies = vec![Reply::ok(
        r#"{"access_token":"a","refresh_token":"r","expires_in":3600,"scope":"https://www.googleapis.com/auth/youtube.readonly"}"#,
    )];
    let ctx = shared_context("oauth-scope", replies);
    let started = begin(&ctx, "youtube");
    let state = query_of(&text(&started, "authorize_url"), "state");
    approve(
        &text(&started, "redirect_uri"),
        &format!("code=c&state={state}"),
    );
    let failed = wait_for(&ctx, &text(&started, "attempt_id"), "failed");
    assert_eq!(
        text(failed.get("error").expect("error"), "code"),
        "scope_missing"
    );
    assert!(
        ctx.credentials
            .stored("keychain:hutch/youtube/yt_ucabc123")
            .is_none()
    );
}

#[test]
fn an_unanswered_sign_in_expires_and_frees_the_port() {
    let ctx = shared_context("oauth-expire", vec![]);
    oauth::put_app(&ctx.service, "tiktok", &app("client-id-123456")).expect("app");
    let started = oauth::start_with(
        &ctx.service,
        "tiktok",
        &Json::object(vec![]),
        Duration::from_millis(150),
    )
    .expect("start");
    wait_for(&ctx, &text(&started, "attempt_id"), "expired");
    let again = oauth::start(&ctx.service, "tiktok", &Json::object(vec![]));
    assert!(again.is_ok(), "an expired attempt must not block a new one");
}
