//! Adapter coverage split from `platform_settings.rs` to stay under the
//! 400-line file limit: YouTube, Instagram, and TikTok publish settings.

use crate::json::Json;
use crate::studio::platform::Platform;
use crate::studio::publisher::{self, PublishErrorKind};
use crate::studio::tests::{Reply, TestContext, context, media_file};

use super::platform_settings::{Call, account, obj, run, s, title_copy, u};

// ---- YouTube adapter ---------------------------------------------------

fn yt_session() -> Reply {
    Reply::ok("{}").with_header("Location", "https://upload.example/session")
}

fn yt_media(ctx: &TestContext, thumb: Option<&[u8]>) -> Json {
    let mut media = media_file(ctx, "renders/short.mp4", b"abcdefgh");
    if let Some(bytes) = thumb {
        std::fs::write(ctx.workspace.join("renders/thumb.jpg"), bytes).expect("thumb");
        crate::studio::util::set(&mut media, "cover_path", s("renders/thumb.jpg"));
    }
    media
}

fn yt_run(
    ctx: &TestContext,
    copy: &Json,
    media: &Json,
) -> Result<publisher::PublishReceipt, publisher::PublishError> {
    let account = account("youtube", None);
    let call = Call {
        platform: Platform::YouTubeShort,
        mode: "direct",
        copy,
        media,
        account: &account,
    };
    run(ctx, &call)
}

#[test]
fn youtube_sets_custom_thumbnail_after_upload() {
    let replies = vec![
        yt_session(),
        Reply::ok(r#"{"id":"vid1"}"#),
        Reply::ok(r#"{"kind":"youtube#thumbnailSetResponse"}"#),
    ];
    let ctx = context("yt-thumb", replies);
    let media = yt_media(&ctx, Some(b"thumbbytes"));
    let receipt = yt_run(&ctx, &title_copy(), &media).expect("publish");
    let thumbnail = receipt
        .metadata
        .get("thumbnail")
        .expect("thumbnail metadata");
    assert_eq!(thumbnail.get("status").and_then(Json::as_str), Some("set"));
    let recorded = ctx.transport.recorded();
    assert_eq!(recorded.len(), 3);
    assert!(
        recorded[2].url.contains("thumbnails/set?videoId=vid1"),
        "{}",
        recorded[2].url
    );
    assert!(
        recorded[2]
            .headers
            .iter()
            .any(|(k, v)| k == "Content-Type" && v == "image/jpeg")
    );
    assert_eq!(recorded[2].body, "thumbbytes");
}

#[test]
fn youtube_thumbnail_failure_is_reported_without_failing_the_published_video() {
    let denied = Reply::status(403, r#"{"error":{"errors":[{"reason":"forbidden"}]}}"#);
    let ctx = context(
        "yt-thumb-fail",
        vec![yt_session(), Reply::ok(r#"{"id":"vid2"}"#), denied],
    );
    let media = yt_media(&ctx, Some(b"thumbbytes"));
    let receipt = yt_run(&ctx, &title_copy(), &media).expect("video stays published");
    assert_eq!(receipt.publish_id, "vid2");
    let thumbnail = receipt
        .metadata
        .get("thumbnail")
        .expect("thumbnail metadata");
    assert_eq!(
        thumbnail.get("status").and_then(Json::as_str),
        Some("failed")
    );
    assert!(thumbnail.get("code").and_then(Json::as_str).is_some());
}

#[test]
fn youtube_oversize_thumbnail_is_refused_before_any_upload() {
    let ctx = context("yt-thumb-big", vec![]);
    let media = yt_media(&ctx, Some(&vec![0u8; 2 * 1024 * 1024 + 1]));
    let error = yt_run(&ctx, &title_copy(), &media).expect_err("too large");
    assert_eq!(error.kind, PublishErrorKind::InvalidRequest);
    assert_eq!(error.code, "thumbnail_too_large");
    assert!(
        ctx.transport.recorded().is_empty(),
        "nothing may be uploaded"
    );
}

#[test]
fn youtube_quota_exhaustion_is_rate_limited_not_a_reauth() {
    let quota =
        r#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded","domain":"youtube.quota"}]}}"#;
    let ctx = context("yt-quota", vec![Reply::status(403, quota)]);
    let media = yt_media(&ctx, None);
    let error = yt_run(&ctx, &title_copy(), &media).expect_err("quota");
    assert_eq!(error.kind, PublishErrorKind::RateLimited);
    assert_eq!(error.code, "youtube_quota_exceeded");
    assert!(error.retry_after_seconds.is_some_and(|seconds| seconds > 0));
    assert!(error.message.contains("quota"), "{}", error.message);
}

#[test]
fn youtube_upload_uses_category_and_tags() {
    let ctx = context("yt-meta", vec![yt_session(), Reply::ok(r#"{"id":"vid3"}"#)]);
    let media = yt_media(&ctx, None);
    let copy = obj(vec![
        ("title", s("Launch")),
        ("category_id", s("24")),
        ("tags", Json::Array(vec![s("studio"), s("launch")])),
    ]);
    yt_run(&ctx, &copy, &media).expect("publish");
    let body = ctx.transport.recorded()[0].body.clone();
    assert!(body.contains(r#""categoryId":"24""#), "{body}");
    assert!(body.contains(r#""tags":["studio","launch"]"#), "{body}");
}

// ---- Instagram adapter -------------------------------------------------

fn ig_replies() -> Vec<Reply> {
    vec![
        Reply::ok(r#"{"id":"c1"}"#),
        Reply::ok(r#"{"status_code":"FINISHED"}"#),
        Reply::ok(r#"{"id":"post-1"}"#),
    ]
}

fn ig_run(
    ctx: &TestContext,
    platform: Platform,
    copy: &Json,
    media: &Json,
) -> Result<publisher::PublishReceipt, publisher::PublishError> {
    let account = account("instagram", Some("17841"));
    run(
        ctx,
        &Call {
            platform,
            mode: "direct",
            copy,
            media,
            account: &account,
        },
    )
}

#[test]
fn instagram_reel_honours_share_to_feed_and_cover_offset() {
    let ctx = context("ig-flags", ig_replies());
    let copy = obj(vec![
        ("description", s("Reel")),
        ("share_to_feed", Json::from(false)),
    ]);
    let media = obj(vec![
        ("public_url", s("https://cdn.example.com/v.mp4")),
        ("cover_offset_ms", u(7500)),
    ]);
    ig_run(&ctx, Platform::InstagramReel, &copy, &media).expect("publish");
    let body = ctx.transport.recorded()[0].body.clone();
    assert!(body.contains("share_to_feed=false"), "{body}");
    assert!(body.contains("thumb_offset=7500"), "{body}");
}

#[test]
fn instagram_reel_defaults_to_feed_and_prefers_a_cover_image() {
    let ctx = context("ig-cover", ig_replies());
    let copy = obj(vec![("description", s("Reel"))]);
    let media = obj(vec![
        ("public_url", s("https://cdn.example.com/v.mp4")),
        ("cover_public_url", s("https://cdn.example.com/cover.jpg")),
        ("cover_offset_ms", u(9000)),
    ]);
    ig_run(&ctx, Platform::InstagramReel, &copy, &media).expect("publish");
    let body = ctx.transport.recorded()[0].body.clone();
    assert!(body.contains("share_to_feed=true"), "{body}");
    assert!(
        body.contains("cover_url=https%3A%2F%2Fcdn.example.com%2Fcover.jpg"),
        "{body}"
    );
    assert!(
        !body.contains("thumb_offset"),
        "cover_url wins over thumb_offset: {body}"
    );
}

#[test]
fn instagram_single_image_publishes_one_container() {
    let ctx = context("ig-image", ig_replies());
    let copy = obj(vec![("description", s("One image"))]);
    let slide = obj(vec![
        ("path", s("a.jpg")),
        ("public_url", s("https://cdn.example.com/a.jpg")),
    ]);
    let media = obj(vec![("slides", Json::Array(vec![slide]))]);
    let receipt = ig_run(&ctx, Platform::InstagramImage, &copy, &media).expect("publish");
    let body = ctx.transport.recorded()[0].body.clone();
    assert!(
        body.contains("image_url=https%3A%2F%2Fcdn.example.com%2Fa.jpg"),
        "{body}"
    );
    assert!(
        !body.contains("REELS") && !body.contains("share_to_feed"),
        "{body}"
    );
    assert_eq!(
        receipt.post_url.as_deref(),
        Some("https://www.instagram.com/p/post-1/")
    );
    let private = obj(vec![(
        "slides",
        Json::Array(vec![obj(vec![("public_url", s("http://127.0.0.1/a.jpg"))])]),
    )]);
    let error = ig_run(
        &context("ig-image-private", vec![]),
        Platform::InstagramImage,
        &copy,
        &private,
    )
    .expect_err("private host");
    assert_eq!(error.kind, PublishErrorKind::StagingRequired);
}

// ---- TikTok adapter ----------------------------------------------------

fn tiktok_direct_init_body(copy: &Json) -> String {
    let replies = vec![
        Reply::ok(r#"{"data":{"privacy_level_options":["SELF_ONLY"]},"error":{"code":"ok"}}"#),
        Reply::ok(
            r#"{"data":{"publish_id":"tt-1","upload_url":"https://upload.example/tt"},"error":{"code":"ok"}}"#,
        ),
        Reply::status(201, "{}"),
        Reply::ok(r#"{"data":{"status":"PUBLISH_COMPLETE"},"error":{"code":"ok"}}"#),
    ];
    let ctx = context("tt-direct", replies);
    let media = media_file(&ctx, "renders/short.mp4", b"vertical-video-bytes");
    let account = account("tiktok", None);
    let call = Call {
        platform: Platform::TikTokVideo,
        mode: "direct",
        copy,
        media: &media,
        account: &account,
    };
    run(&ctx, &call).expect("direct post");
    ctx.transport.recorded()[1].body.clone()
}

#[test]
fn tiktok_direct_post_applies_interaction_toggles() {
    let toggles = obj(vec![
        ("allow_comments", Json::from(true)),
        ("allow_duet", Json::from(false)),
        ("allow_stitch", Json::from(true)),
    ]);
    let copy = obj(vec![
        ("title", s("Launch")),
        ("privacy_level", s("SELF_ONLY")),
        ("tiktok", toggles),
    ]);
    let body = tiktok_direct_init_body(&copy);
    assert!(body.contains(r#""disable_comment":false"#), "{body}");
    assert!(body.contains(r#""disable_duet":true"#), "{body}");
    assert!(body.contains(r#""disable_stitch":false"#), "{body}");
}

#[test]
fn tiktok_direct_post_keeps_every_interaction_off_by_default() {
    let copy = obj(vec![
        ("title", s("Launch")),
        ("privacy_level", s("SELF_ONLY")),
    ]);
    let body = tiktok_direct_init_body(&copy);
    for flag in ["disable_comment", "disable_duet", "disable_stitch"] {
        assert!(
            body.contains(&format!(r#""{flag}":true"#)),
            "{flag}: {body}"
        );
    }
}
