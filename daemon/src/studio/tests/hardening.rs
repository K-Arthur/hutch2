//! Creator Phase 4 hardening: token refresh before publish, Retry-After
//! backoff and scheduler retries through real adapters.

use crate::json::Json;
use crate::studio::publisher::{
    self, PublishErrorKind, PublishRequest, PublisherAccount, TokenBundle,
};
use crate::studio::tests::{Reply, TestContext, context, media_file, plan_json, ready_short};
use crate::studio::{accounts, platform::Platform};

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

fn connect_youtube_with_ttl(ctx: &TestContext, access: &str, expires_in: u64) {
    let tokens = Json::object(vec![
        ("access_token", Json::string(access)),
        ("refresh_token", Json::string("refresh-1")),
        ("client_id", Json::string("client-id")),
        ("client_secret", Json::string("client-secret")),
        ("expires_in", Json::from(expires_in)),
    ]);
    let fields = Json::object(vec![
        ("platform", Json::string("youtube")),
        ("account_id", Json::string("acct_yt_1")),
        ("label", Json::string("YouTube unit")),
        ("tokens", tokens),
    ]);
    accounts::upsert_account(&ctx.service, &fields).expect("account");
}

#[test]
fn expired_access_token_is_refreshed_before_direct_publish() {
    let ctx = context(
        "yt-refresh-publish",
        vec![
            Reply::ok(r#"{"access_token":"fresh-access","expires_in":3600}"#),
            Reply::ok("{}").with_header("Location", "https://upload.example/session"),
            Reply::ok(r#"{"id":"vid-fresh"}"#),
        ],
    );
    connect_youtube_with_ttl(&ctx, "old-access", 30);
    let (plan_id, item_id) = ready_short(&ctx, "youtube_short", "direct", Some("acct_yt_1"));
    let published = ctx
        .service
        .publish_item(&plan_id, &item_id, &Json::object(vec![]))
        .expect("publish");
    assert_eq!(
        published
            .get("provider")
            .and_then(|p| p.get("publish_id"))
            .and_then(Json::as_str),
        Some("vid-fresh")
    );
    let recorded = ctx.transport.recorded();
    assert_eq!(recorded.len(), 3, "{recorded:?}");
    assert!(
        recorded[0].url.contains("oauth2.googleapis.com/token"),
        "{}",
        recorded[0].url
    );
    assert!(recorded[0].body.contains("refresh_token=refresh-1"));
    assert!(
        recorded[1]
            .headers
            .iter()
            .any(|(key, value)| key == "Authorization" && value == "Bearer fresh-access"),
        "{:?}",
        recorded[1].headers
    );
    let stored = ctx
        .credentials
        .stored("keychain:hutch/youtube/acct_yt_1")
        .expect("stored token");
    assert!(stored.contains("fresh-access") && !stored.contains("old-access"));
}

#[test]
fn transient_or_rate_limited_refresh_failure_keeps_account_connected() {
    for (status, expected_status, expected_code) in [
        (503, 502, "provider_unavailable"),
        (429, 429, "rate_limited"),
    ] {
        let ctx = context(
            "refresh-transient",
            vec![Reply::status(status, r#"{"error":"busy"}"#)],
        );
        connect_youtube_with_ttl(&ctx, "old-access", 30);
        let now = accounts::now_epoch().expect("now");
        let error = accounts::refresh_account(&ctx.service, "acct_yt_1", now)
            .expect_err("refresh should fail");
        assert_eq!(error.0, expected_status, "{error:?}");
        assert_eq!(error.1, expected_code, "{error:?}");
        let list = accounts::list_accounts(&ctx.service).expect("list");
        assert_ne!(
            list[0].get("expiry_state").and_then(Json::as_str),
            Some("reauth_required"),
            "{:?}",
            list[0]
        );
    }
}

#[test]
fn youtube_retry_after_header_is_honored() {
    let ctx = context(
        "yt-retry-header",
        vec![
            Reply::status(
                429,
                r#"{"error":{"errors":[{"reason":"rateLimitExceeded"}]}}"#,
            )
            .with_header("Retry-After", "120"),
        ],
    );
    let media = media_file(&ctx, "renders/short.mp4", b"abcdefgh");
    let copy = Json::object(vec![("title", Json::string("Rate limit"))]);
    let account = PublisherAccount {
        account_id: "acct_yt_1".to_string(),
        platform: "youtube".to_string(),
        handle: None,
        external_account_id: None,
        token: Some(token_bundle("access-1", "refresh-1")),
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
        scheduled_for: None,
        account: Some(&account),
    };
    let adapter = publisher::select_publisher(Platform::YouTubeShort, "direct").expect("adapter");
    let error = adapter
        .publish(&request, ctx.transport.as_ref())
        .expect_err("rate limited");
    assert_eq!(error.kind, PublishErrorKind::RateLimited);
    assert_eq!(error.retry_after_seconds, Some(120));
}

fn schedule_direct_item(ctx: &TestContext) -> (String, String) {
    let plan = ctx
        .service
        .create_plan(&Json::object(vec![(
            "campaign",
            Json::object(vec![("name", Json::string("Retry"))]),
        )]))
        .expect("plan");
    let plan_id = plan
        .get("plan_id")
        .and_then(Json::as_str)
        .expect("plan id")
        .to_string();
    let media = media_file(ctx, "renders/short.mp4", b"vertical-video-bytes");
    let item = ctx
        .service
        .add_item(
            &plan_id,
            &Json::object(vec![
                ("platform", Json::string("youtube_short")),
                ("publish_mode", Json::string("direct")),
                ("account_id", Json::string("acct_yt_1")),
                (
                    "copy",
                    Json::object(vec![("title", Json::string("Retry cut"))]),
                ),
                ("media", media),
            ]),
        )
        .expect("item");
    let item_id = item
        .get("item_id")
        .and_then(Json::as_str)
        .expect("item id")
        .to_string();
    ctx.service.submit_item(&plan_id, &item_id).expect("submit");
    ctx.service
        .schedule_item(
            &plan_id,
            &item_id,
            &Json::object(vec![
                ("scheduled_for", Json::string("2026-12-28T17:00:00Z")),
                ("timezone", Json::string("UTC")),
            ]),
        )
        .expect("schedule");
    ctx.service
        .approve_item(
            &plan_id,
            &item_id,
            &Json::object(vec![
                ("approved", Json::from(true)),
                ("decided_by", Json::string("unit")),
            ]),
        )
        .expect("approve");
    (plan_id, item_id)
}

fn first_item(plan: &Json) -> &Json {
    plan.get("items")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .expect("item")
}

fn assert_first_attempt_failed(ctx: &TestContext, plan_id: &str) {
    let plan = plan_json(ctx, plan_id);
    let item = first_item(&plan);
    assert_eq!(item.get("state").and_then(Json::as_str), Some("failed"));
    let provider = item.get("provider").expect("provider");
    assert_eq!(
        provider.get("next_attempt_at").and_then(Json::as_str),
        Some("2026-12-28T17:02:01Z")
    );
    assert_eq!(
        provider
            .get("last_error")
            .and_then(|error| error.get("code"))
            .and_then(Json::as_str),
        Some("rate_limited")
    );
}

#[test]
fn scheduler_retries_rate_limited_direct_publish_after_retry_after() {
    let ctx = context(
        "yt-scheduler-retry",
        vec![
            Reply::status(
                429,
                r#"{"error":{"errors":[{"reason":"rateLimitExceeded"}]}}"#,
            )
            .with_header("Retry-After", "120"),
            Reply::ok("{}").with_header("Location", "https://upload.example/session"),
            Reply::ok(r#"{"id":"vid-retry"}"#),
        ],
    );
    connect_youtube_with_ttl(&ctx, "access-1", 31_536_000);
    let (plan_id, _) = schedule_direct_item(&ctx);
    ctx.service
        .process_due("2026-12-28T17:00:01Z")
        .expect("first tick");
    assert_first_attempt_failed(&ctx, &plan_id);
    let report = ctx
        .service
        .process_due("2026-12-28T17:02:02Z")
        .expect("second tick");
    assert!(report.get("events").is_some(), "{report}");
    let plan = plan_json(&ctx, &plan_id);
    let item = first_item(&plan);
    assert_eq!(
        item.get("state").and_then(Json::as_str),
        Some("published"),
        "{item}"
    );
    assert_eq!(
        item.get("provider")
            .and_then(|p| p.get("attempts"))
            .and_then(Json::as_u64),
        Some(2)
    );
    assert_eq!(ctx.transport.recorded().len(), 3);
}
