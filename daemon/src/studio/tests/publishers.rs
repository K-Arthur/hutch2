//! Adapter protocol tests against an in-memory HTTP transport.

use crate::json::Json;
use crate::studio::publisher::{
    self, PublishErrorKind, PublishRequest, PublisherAccount, TokenBundle,
};
use crate::studio::tests::{Recorded, Reply, context, media_file};
use crate::studio::{accounts, platform::Platform};

fn assert_youtube_upload_requests(recorded: &[Recorded]) {
    assert_eq!(recorded.len(), 3);
    assert!(
        recorded[0].url.contains("uploadType=resumable"),
        "{}",
        recorded[0].url
    );
    assert!(
        recorded[0]
            .body
            .contains("\"publishAt\":\"2099-01-01T00:00:00Z\""),
        "{}",
        recorded[0].body
    );
    assert!(
        recorded[0].body.contains("\"privacyStatus\":\"private\""),
        "{}",
        recorded[0].body
    );
    assert!(
        recorded[0]
            .headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer access-1")
    );
    assert!(
        recorded[1]
            .headers
            .iter()
            .any(|(k, v)| k == "Content-Range" && v == "bytes 0-7/8")
    );
    assert!(
        recorded[2]
            .headers
            .iter()
            .any(|(k, v)| k == "Content-Range" && v == "bytes 5-7/8")
    );
    assert_eq!(recorded[2].body, "fgh");
}

fn token_bundle(access: &str, refresh: &str) -> TokenBundle {
    TokenBundle::parse_secret(
        &Json::object(vec![
            ("access_token", Json::string(access)),
            ("refresh_token", Json::string(refresh)),
            ("client_id", Json::string("cid")),
            ("client_secret", Json::string("csecret")),
            ("expires_in", Json::from(3600u64)),
        ])
        .to_string(),
    )
    .expect("token bundle")
}

#[test]
fn youtube_upload_handles_308_offset_recovery_and_publish_at() {
    let session = Reply::ok("{}").with_header("Location", "https://upload.example/session");
    let resume = Reply::status(308, "").with_header("Range", "bytes=0-4");
    let done = Reply::ok(r#"{"id":"vid123"}"#);
    let ctx = context("yt-upload", vec![session, resume, done]);
    let media = media_file(&ctx, "renders/short.mp4", b"abcdefgh");
    let copy = Json::object(vec![
        ("title", Json::string("Launch")),
        ("privacy", Json::string("private")),
    ]);
    let token = token_bundle("access-1", "refresh-1");
    let account = PublisherAccount {
        account_id: "acct_yt_1".to_string(),
        platform: "youtube".to_string(),
        handle: None,
        external_account_id: None,
        token: Some(token),
    };
    let request = PublishRequest {
        plan_id: "plan",
        item_id: "item",
        platform: Platform::YouTubeShort,
        publish_mode: "direct",
        idempotency_key: "key-1",
        copy: &copy,
        media: Some(&media),
        workspace: &ctx.workspace,
        app_data: &ctx.app_data,
        scheduled_for: Some("2099-01-01T00:00:00Z"),
        account: Some(&account),
    };
    let adapter = publisher::select_publisher(Platform::YouTubeShort, "direct").expect("adapter");
    let receipt = adapter
        .publish(&request, ctx.transport.as_ref())
        .expect("publish");
    assert_eq!(receipt.publish_id, "vid123");
    assert_eq!(
        receipt.post_url.as_deref(),
        Some("https://www.youtube.com/shorts/vid123")
    );
    assert_youtube_upload_requests(&ctx.transport.recorded());
}

#[test]
fn instagram_publishes_reel_after_container_poll() {
    let ctx = context(
        "ig-reel",
        vec![
            Reply::ok(r#"{"id":"container-1"}"#),
            Reply::ok(r#"{"status_code":"FINISHED"}"#),
            Reply::ok(r#"{"id":"post-1"}"#),
        ],
    );
    let media = Json::object(vec![(
        "public_url",
        Json::string("https://cdn.example.com/video.mp4"),
    )]);
    let copy = Json::object(vec![("description", Json::string("Launch reel"))]);
    let account = instagram_account();
    let request = instagram_request(&ctx, &copy, &media, &account);
    let adapter = publisher::select_publisher(Platform::InstagramReel, "direct").expect("adapter");
    let receipt = adapter
        .publish(&request, ctx.transport.as_ref())
        .expect("publish");
    assert_eq!(receipt.publish_id, "post-1");
    assert_eq!(
        receipt.post_url.as_deref(),
        Some("https://www.instagram.com/reel/post-1/")
    );
    let recorded = ctx.transport.recorded();
    assert!(
        recorded[0].url.contains("/17841/media"),
        "{}",
        recorded[0].url
    );
    assert!(
        recorded[0].body.contains("media_type=REELS"),
        "{}",
        recorded[0].body
    );
    assert!(
        recorded[2].url.contains("/17841/media_publish"),
        "{}",
        recorded[2].url
    );
}

fn instagram_account() -> PublisherAccount {
    PublisherAccount {
        account_id: "acct_ig_1".to_string(),
        platform: "instagram".to_string(),
        handle: None,
        external_account_id: Some("17841".to_string()),
        token: Some(token_bundle("ig-access", "ig-refresh")),
    }
}

#[test]
fn instagram_requires_public_https_staging() {
    let ctx = context("ig-staging", vec![]);
    let copy = Json::object(vec![("description", Json::string("Launch reel"))]);
    let account = instagram_account();
    let adapter = publisher::select_publisher(Platform::InstagramReel, "direct").expect("adapter");
    for url in [
        None,
        Some("http://127.0.0.1/video.mp4"),
        Some("https://192.168.1.5/video.mp4"),
    ] {
        let media = match url {
            Some(url) => Json::object(vec![("public_url", Json::string(url))]),
            None => Json::object(vec![("path", Json::string("renders/short.mp4"))]),
        };
        let request = instagram_request(&ctx, &copy, &media, &account);
        let error = adapter
            .publish(&request, ctx.transport.as_ref())
            .expect_err("staging refused");
        assert_eq!(error.kind, PublishErrorKind::StagingRequired, "{error:?}");
    }
}

fn instagram_request<'a>(
    ctx: &'a crate::studio::tests::TestContext,
    copy: &'a Json,
    media: &'a Json,
    account: &'a PublisherAccount,
) -> PublishRequest<'a> {
    PublishRequest {
        plan_id: "plan",
        item_id: "item",
        platform: Platform::InstagramReel,
        publish_mode: "direct",
        idempotency_key: "ig-key",
        copy,
        media: Some(media),
        workspace: &ctx.workspace,
        app_data: &ctx.app_data,
        scheduled_for: None,
        account: Some(account),
    }
}

#[test]
fn tiktok_inbox_publish_returns_drafted_in_app() {
    let ctx = context(
        "tt-inbox",
        vec![
            Reply::ok(r#"{"data":{"privacy_level_options":["SELF_ONLY"]},"error":{"code":"ok"}}"#),
            Reply::ok(
                r#"{"data":{"publish_id":"tt-pub-1","upload_url":"https://upload.example/tt"},"error":{"code":"ok"}}"#,
            ),
            Reply::status(201, "{}"),
        ],
    );
    let media = media_file(&ctx, "renders/short.mp4", b"vertical-video-bytes");
    let copy = Json::object(vec![("title", Json::string("Launch"))]);
    let account = PublisherAccount {
        account_id: "acct_tt_1".to_string(),
        platform: "tiktok".to_string(),
        handle: None,
        external_account_id: None,
        token: Some(token_bundle("tt-access", "tt-refresh")),
    };
    let request = PublishRequest {
        plan_id: "plan",
        item_id: "item",
        platform: Platform::TikTokVideo,
        publish_mode: "inbox",
        idempotency_key: "tt-key",
        copy: &copy,
        media: Some(&media),
        workspace: &ctx.workspace,
        app_data: &ctx.app_data,
        scheduled_for: None,
        account: Some(&account),
    };
    let adapter = publisher::select_publisher(Platform::TikTokVideo, "inbox").expect("adapter");
    let receipt = adapter
        .publish(&request, ctx.transport.as_ref())
        .expect("publish");
    assert_eq!(receipt.publish_id, "tt-pub-1");
    assert_eq!(receipt.status.as_str(), "drafted_in_app");
    let recorded = ctx.transport.recorded();
    assert!(
        recorded[0].url.contains("creator_info/query"),
        "{}",
        recorded[0].url
    );
    assert!(
        recorded[1].url.contains("inbox/video/init"),
        "{}",
        recorded[1].url
    );
    assert_eq!(recorded[2].method, "PUT");
    assert!(
        recorded[2].url.contains("upload.example/tt"),
        "{}",
        recorded[2].url
    );
}

#[test]
fn tiktok_refresh_requires_rotated_refresh_token() {
    let ctx = context(
        "tt-refresh",
        vec![
            Reply::ok(
                r#"{"access_token":"new-access","refresh_token":"new-refresh","expires_in":86400,"refresh_expires_in":31536000}"#,
            ),
            Reply::ok(r#"{"access_token":"no-rotate"}"#),
        ],
    );
    let adapter = publisher::select_publisher(Platform::TikTokVideo, "inbox").expect("adapter");
    let old = token_bundle("old-access", "old-refresh");
    let rotated = adapter
        .refresh_auth(&old, ctx.transport.as_ref())
        .expect("refresh");
    assert_eq!(rotated.access_token, "new-access");
    assert_eq!(rotated.refresh_token.as_deref(), Some("new-refresh"));
    assert_eq!(rotated.expires_in, Some(86_400));
    let error = adapter
        .refresh_auth(&old, ctx.transport.as_ref())
        .expect_err("rotation missing");
    assert_eq!(error.kind, PublishErrorKind::AuthRequired);
    assert_eq!(error.code, "refresh_rotation_missing");
}

#[test]
fn account_refresh_persists_rotated_token_then_marks_reauth_on_failure() {
    let ok_ctx = context(
        "acct-refresh",
        vec![Reply::ok(
            r#"{"access_token":"new-access","refresh_token":"new-refresh","expires_in":86400,"refresh_expires_in":31536000}"#,
        )],
    );
    let account = Json::object(vec![
        ("platform", Json::string("tiktok")),
        ("account_id", Json::string("acct_tt_9")),
        (
            "tokens",
            Json::object(vec![
                ("access_token", Json::string("old-access")),
                ("refresh_token", Json::string("old-refresh")),
                ("client_id", Json::string("ck")),
                ("client_secret", Json::string("cs")),
                ("expires_in", Json::from(60u64)),
            ]),
        ),
    ]);
    let reference = "keychain:hutch/tiktok/acct_tt_9";
    accounts::upsert_account(&ok_ctx.service, &account).expect("connect");
    assert!(
        ok_ctx
            .credentials
            .stored(reference)
            .is_some_and(|s| s.contains("old-refresh"))
    );
    let refreshed =
        accounts::refresh_account(&ok_ctx.service, "acct_tt_9", 1_800_000_000).expect("refresh");
    assert_eq!(
        refreshed.get("expiry_state").and_then(Json::as_str),
        Some("valid")
    );
    let stored = ok_ctx.credentials.stored(reference).expect("stored token");
    assert!(
        stored.contains("new-refresh") && stored.contains("new-access"),
        "{stored}"
    );
    assert!(!stored.contains("old-refresh"));
    assert_refresh_failure(&account, reference);
}

fn assert_refresh_failure(account: &Json, reference: &str) {
    let fail_ctx = context("acct-refresh-fail", vec![Reply::status(401, "denied")]);
    accounts::upsert_account(&fail_ctx.service, account).expect("connect");
    let error = accounts::refresh_account(&fail_ctx.service, "acct_tt_9", 1_800_000_000)
        .expect_err("refresh fails");
    assert_eq!(error.0, 502);
    let list = accounts::list_accounts(&fail_ctx.service).expect("list");
    assert_eq!(
        list[0].get("expiry_state").and_then(Json::as_str),
        Some("reauth_required")
    );
    assert!(
        fail_ctx
            .credentials
            .stored(reference)
            .is_some_and(|s| s.contains("old-refresh"))
    );
}

#[test]
fn dry_run_receipt_is_deterministic_per_idempotency_key() {
    let ctx = context("dry-run-unit", vec![]);
    let copy = Json::object(vec![("title", Json::string("Dry"))]);
    let media = media_file(&ctx, "renders/short.mp4", b"vertical");
    let request = PublishRequest {
        plan_id: "plan",
        item_id: "item",
        platform: Platform::YouTubeShort,
        publish_mode: "dry_run",
        idempotency_key: "same-key",
        copy: &copy,
        media: Some(&media),
        workspace: &ctx.workspace,
        app_data: &ctx.app_data,
        scheduled_for: None,
        account: None,
    };
    let adapter = publisher::select_publisher(Platform::YouTubeShort, "dry_run").expect("adapter");
    let first = adapter
        .publish(&request, ctx.transport.as_ref())
        .expect("first");
    let second = adapter
        .publish(&request, ctx.transport.as_ref())
        .expect("second");
    assert_eq!(first.publish_id, second.publish_id);
    assert!(first.publish_id.starts_with("dryrun-"));
    assert!(ctx.transport.recorded().is_empty());
}
