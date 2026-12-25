//! Creator Phase 4 publisher hardening: TikTok unaudited Direct Post fallback
//! and Instagram container timeout with staged-asset cleanup.

use crate::json::Json;
use crate::studio::staging;
use crate::studio::tests::{Reply, TestContext, context, media_file};

use super::phase4_common::{
    Scheduled, nested, obj, s, schedule, scheduled_vertical, stored_item, text_at,
};

#[test]
fn tiktok_unaudited_direct_post_falls_back_to_inbox_draft_guidance() {
    let rejected = Reply::status(
        403,
        r#"{"error":{"code":"unaudited_client_can_only_post_to_private_accounts","message":"app not audited"}}"#,
    );
    let ctx = context(
        "phase4-tt-unaudited",
        vec![
            Reply::ok(r#"{"data":{"privacy_level_options":["SELF_ONLY"]},"error":{"code":"ok"}}"#),
            rejected,
            Reply::ok(
                r#"{"data":{"publish_id":"tt-inbox-1","upload_url":"https://upload.example/inbox"},"error":{"code":"ok"}}"#,
            ),
            Reply::status(201, "{}"),
        ],
    );
    connect_tiktok(&ctx);
    let copy = obj(vec![
        ("title", s("Launch")),
        ("privacy_level", s("SELF_ONLY")),
    ]);
    let (plan_id, item_id) = scheduled_vertical(
        &ctx,
        "tiktok_video",
        "acct_tt_1",
        copy,
        b"vertical-video-bytes",
        "2099-01-01T00:00:00Z",
    );
    let published = ctx
        .service
        .publish_item(&plan_id, &item_id, &obj(vec![]))
        .expect("fallback publish");
    assert_eq!(text_at(&published, &["state"]), "drafted_in_app");
    let provider = published.get("provider").expect("provider");
    let handoff = text_at(provider, &["guidance"]);
    assert!(
        handoff.contains("Inbox Draft") && handoff.contains("audited"),
        "{handoff}"
    );
    assert_eq!(
        text_at(provider, &["metadata", "direct_post_fallback"]),
        "unaudited_app_inbox_draft"
    );
    let recorded = ctx.transport.recorded();
    let urls: Vec<&str> = recorded.iter().map(|item| item.url.as_str()).collect();
    assert_eq!(recorded.len(), 4, "{urls:?}");
    assert!(
        recorded[1].url.contains("post/publish/video/init/"),
        "{urls:?}"
    );
    assert!(recorded[2].url.contains("inbox/video/init/"), "{urls:?}");
    assert_eq!(recorded[3].method, "PUT");
}

fn connect_tiktok(ctx: &TestContext) {
    super::phase4_common::connect_account(&ctx.service, "tiktok", "acct_tt_1", None);
}

fn configure_staging(ctx: &TestContext) {
    staging::put(
        &ctx.service,
        &obj(vec![
            ("tier", s("s3")),
            ("endpoint", s("https://acct.r2.cloudflarestorage.com/")),
            ("bucket", s("hutch-staging")),
            ("region", s("auto")),
            ("key_prefix", s("hutch/out")),
            ("access_key_id", s("AKIAIOSFODNN7EXAMPLE")),
            (
                "secret_access_key",
                s("wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"),
            ),
        ]),
    )
    .expect("staging config");
}

fn timeout_replies() -> Vec<Reply> {
    let mut replies = vec![
        Reply::status(200, ""),
        Reply::status(200, ""),
        Reply::ok(r#"{"id":"ig-container-1"}"#),
    ];
    replies.extend((0..12).map(|_| Reply::ok(r#"{"status_code":"IN_PROGRESS"}"#)));
    replies.extend([Reply::status(204, ""), Reply::status(204, "")]);
    replies
}

#[test]
fn instagram_container_timeout_cleans_up_staged_assets() {
    let ctx = context("phase4-ig-timeout", timeout_replies());
    configure_staging(&ctx);
    super::phase4_common::connect_account(&ctx.service, "instagram", "acct_ig_1", Some("17841"));
    let mut media = media_file(&ctx, "renders/reel.mp4", b"reel-bytes");
    std::fs::write(ctx.workspace.join("renders/cover.jpg"), b"cover-bytes").expect("cover");
    crate::studio::util::set(&mut media, "cover_path", s("renders/cover.jpg"));
    let copy = obj(vec![("description", s("Phase 4 reel"))]);
    let (plan_id, item_id) = schedule(Scheduled {
        ctx: &ctx,
        platform: "instagram_reel",
        mode: "direct",
        account_id: "acct_ig_1",
        copy,
        media,
        slot: "2099-01-01T00:00:00Z",
    });
    let error = ctx
        .service
        .publish_item(&plan_id, &item_id, &obj(vec![]))
        .expect_err("container timeout must fail the attempt");
    assert_eq!(error.1, "publish_failed");
    let item = stored_item(&ctx, &plan_id, &item_id);
    assert_eq!(text_at(&item, &["state"]), "failed");
    assert_eq!(
        text_at(&item, &["provider", "last_error", "code"]),
        "container_timeout"
    );
    assert_eq!(
        nested(&item, &["provider", "last_error", "retryable"]).and_then(Json::as_bool),
        Some(true)
    );
    let recorded = ctx.transport.recorded();
    let base = |url: &str| url.split('?').next().unwrap_or(url).to_string();
    let puts: Vec<String> = recorded
        .iter()
        .filter(|request| request.method == "PUT")
        .map(|request| base(&request.url))
        .collect();
    let deletes: Vec<String> = recorded
        .iter()
        .filter(|request| request.method == "DELETE")
        .map(|request| base(&request.url))
        .collect();
    assert_eq!(puts.len(), 2, "{recorded:?}");
    assert_eq!(
        puts, deletes,
        "every staged object must be deleted after timeout"
    );
    let polls = recorded
        .iter()
        .filter(|request| request.method == "GET" && request.url.contains("fields=status_code"))
        .count();
    assert_eq!(polls, 12);
}
