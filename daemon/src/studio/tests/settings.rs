//! The TikTok Inbox safeguard: new TikTok posts default to the Inbox, the
//! switch is persisted, and an explicit publish mode always wins.

use crate::json::Json;
use crate::studio::settings;
use crate::studio::tests::{TestContext, context, media_file};

fn plan_id(ctx: &TestContext) -> String {
    let plan = ctx
        .service
        .create_plan(&Json::object(vec![(
            "campaign",
            Json::object(vec![("name", Json::string("Defaults"))]),
        )]))
        .expect("plan");
    plan.get("plan_id")
        .and_then(Json::as_str)
        .expect("plan id")
        .to_string()
}

fn add(ctx: &TestContext, platform: &str, mode: Option<&str>) -> String {
    let plan = plan_id(ctx);
    let mut fields = vec![
        ("platform", Json::string(platform)),
        ("copy", Json::object(vec![("title", Json::string("Cut"))])),
        ("media", media_file(ctx, "renders/a.mp4", b"video-bytes")),
    ];
    if let Some(mode) = mode {
        fields.push(("publish_mode", Json::string(mode)));
    }
    let item = ctx
        .service
        .add_item(&plan, &Json::object(fields))
        .expect("item");
    item.get("publish_mode")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

#[test]
fn the_safeguard_is_on_by_default_and_new_tiktok_posts_start_in_the_inbox() {
    let ctx = context("set-default", vec![]);
    assert!(settings::tiktok_inbox_default(&ctx.service).expect("read"));
    assert_eq!(add(&ctx, "tiktok_video", None), "inbox");
    assert_eq!(add(&ctx, "youtube_short", None), "dry_run");
    assert_eq!(add(&ctx, "instagram_reel", None), "dry_run");
}

#[test]
fn an_explicit_mode_always_wins_over_the_safeguard() {
    let ctx = context("set-explicit", vec![]);
    assert_eq!(add(&ctx, "tiktok_video", Some("direct")), "direct");
    assert_eq!(add(&ctx, "tiktok_video", Some("export")), "export");
}

#[test]
fn turning_the_safeguard_off_is_persisted_and_restores_dry_run() {
    let ctx = context("set-off", vec![]);
    let body = Json::object(vec![("tiktok_inbox_default", Json::from(false))]);
    let saved = settings::put(&ctx.service, &body).expect("save");
    assert_eq!(
        saved.get("tiktok_inbox_default").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(add(&ctx, "tiktok_video", None), "dry_run");
    let again = settings::view(&ctx.service).expect("view");
    assert_eq!(
        again.get("tiktok_inbox_default").and_then(Json::as_bool),
        Some(false)
    );
}

#[test]
fn unknown_settings_are_rejected() {
    let ctx = context("set-unknown", vec![]);
    let body = Json::object(vec![("surprise", Json::from(true))]);
    let err = settings::put(&ctx.service, &body).expect_err("unknown field");
    assert_eq!(err.1, "invalid_request");
}
