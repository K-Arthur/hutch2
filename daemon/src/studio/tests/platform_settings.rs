//! Platform-settings coverage: YouTube thumbnail, category, tags and quota;
//! Instagram format, share-to-feed and cover; TikTok codec and interaction
//! toggles; field normalization and content-hash stability.

use crate::json::Json;
use crate::studio::model::compute_content_hash;
use crate::studio::platform::{Platform, validate_item};
use crate::studio::publisher::{self, PublishRequest, PublisherAccount, TokenBundle};
use crate::studio::tests::{TestContext, context, media_file};

pub(super) fn s(value: &str) -> Json {
    Json::string(value)
}

pub(super) fn u(value: u64) -> Json {
    Json::from(value)
}

pub(super) fn obj(fields: Vec<(&str, Json)>) -> Json {
    Json::object(fields)
}

fn item(platform: &str, copy: Json, media: Json) -> Json {
    obj(vec![
        ("platform", s(platform)),
        ("copy", copy),
        ("media", media),
    ])
}

fn codes(item: &Json) -> Vec<String> {
    validate_item(item).into_iter().map(|v| v.code).collect()
}

fn vertical(extra: Vec<(&str, Json)>) -> Json {
    let mut fields = vec![
        ("path", s("renders/short.mp4")),
        ("duration_us", u(34_000_000)),
        ("width", u(1080)),
        ("height", u(1920)),
    ];
    fields.retain(|(key, _)| !extra.iter().any(|(over, _)| over == key));
    fields.extend(extra);
    obj(fields)
}

pub(super) fn title_copy() -> Json {
    obj(vec![
        ("title", s("Launch")),
        ("description", s("Launch day")),
    ])
}

fn bundle() -> TokenBundle {
    let secret = obj(vec![
        ("access_token", s("access-1")),
        ("refresh_token", s("refresh-1")),
        ("client_id", s("cid")),
        ("client_secret", s("csecret")),
        ("expires_in", u(3600)),
    ]);
    TokenBundle::parse_secret(&secret.to_string()).expect("token bundle")
}

pub(super) fn account(platform: &str, external: Option<&str>) -> PublisherAccount {
    PublisherAccount {
        account_id: format!("acct_{platform}"),
        platform: platform.to_string(),
        handle: None,
        external_account_id: external.map(str::to_string),
        token: Some(bundle()),
    }
}

pub(super) struct Call<'a> {
    pub(super) platform: Platform,
    pub(super) mode: &'a str,
    pub(super) copy: &'a Json,
    pub(super) media: &'a Json,
    pub(super) account: &'a PublisherAccount,
}

pub(super) fn run(
    ctx: &TestContext,
    call: &Call<'_>,
) -> Result<publisher::PublishReceipt, publisher::PublishError> {
    let request = PublishRequest {
        plan_id: "plan",
        item_id: "item",
        platform: call.platform,
        publish_mode: call.mode,
        idempotency_key: "key-1",
        copy: call.copy,
        media: Some(call.media),
        workspace: &ctx.workspace,
        app_data: &ctx.app_data,
        scheduled_for: None,
        account: Some(call.account),
    };
    let adapter = publisher::select_publisher(call.platform, call.mode).expect("adapter");
    adapter.publish(&request, ctx.transport.as_ref())
}

// ---- validators --------------------------------------------------------

#[test]
fn youtube_thumbnail_is_limited_to_2_mb_jpg_or_png() {
    let with_cover = |cover: &str, size: u64| {
        let media = vertical(vec![
            ("cover_path", s(cover)),
            ("cover_size_bytes", u(size)),
        ]);
        item("youtube_short", title_copy(), media)
    };
    let limit = 2 * 1024 * 1024;
    assert!(
        !codes(&with_cover("thumb.jpg", limit))
            .iter()
            .any(|c| c.starts_with("thumbnail"))
    );
    assert!(
        codes(&with_cover("thumb.png", limit + 1)).contains(&"thumbnail_too_large".to_string())
    );
    assert!(
        codes(&with_cover("thumb.webp", 1000)).contains(&"thumbnail_format_invalid".to_string())
    );
}

#[test]
fn youtube_tags_and_category_are_validated() {
    let long_tags = Json::Array(
        (0..30)
            .map(|i| s(&format!("tag-number-{i:02}-padding")))
            .collect(),
    );
    let copy = obj(vec![
        ("title", s("Launch")),
        ("tags", long_tags),
        ("category_id", s("abc")),
    ]);
    let found = codes(&item(
        "youtube_long",
        copy,
        vertical(vec![("width", u(1920)), ("height", u(1080))]),
    ));
    assert!(found.contains(&"tags_too_long".to_string()), "{found:?}");
    assert!(found.contains(&"invalid_category".to_string()), "{found:?}");
    let good = obj(vec![
        ("title", s("Launch")),
        ("tags", Json::Array(vec![s("studio")])),
        ("category_id", s("24")),
    ]);
    let media = vertical(vec![("width", u(1920)), ("height", u(1080))]);
    let found = codes(&item("youtube_long", good, media));
    assert!(
        !found.contains(&"tags_too_long".to_string())
            && !found.contains(&"invalid_category".to_string())
    );
}

#[test]
fn instagram_single_image_needs_exactly_one_slide() {
    let slide = |name: &str| obj(vec![("path", s(name))]);
    let media = |slides: Vec<Json>| obj(vec![("slides", Json::Array(slides))]);
    let copy = obj(vec![("description", s("One image"))]);
    let two = item(
        "instagram_image",
        copy.clone(),
        media(vec![slide("a.jpg"), slide("b.jpg")]),
    );
    assert!(codes(&two).contains(&"slide_count_out_of_range".to_string()));
    let one = item("instagram_image", copy, media(vec![slide("a.jpg")]));
    assert!(codes(&one).is_empty(), "{:?}", codes(&one));
}

#[test]
fn instagram_cover_offset_must_sit_inside_the_video() {
    let reel = |offset: u64| {
        item(
            "instagram_reel",
            title_copy(),
            vertical(vec![("cover_offset_ms", u(offset))]),
        )
    };
    assert!(codes(&reel(40_000)).contains(&"cover_offset_out_of_range".to_string()));
    assert!(!codes(&reel(7_500)).contains(&"cover_offset_out_of_range".to_string()));
}

#[test]
fn tiktok_checks_codec_and_container() {
    let video = |path: &str, codec: &str| {
        let media = vertical(vec![("path", s(path)), ("video_codec", s(codec))]);
        item("tiktok_video", title_copy(), media)
    };
    assert!(
        codes(&video("renders/a.mp4", "prores")).contains(&"video_codec_unsupported".to_string())
    );
    assert!(
        codes(&video("renders/a.avi", "h264")).contains(&"video_container_unsupported".to_string())
    );
    assert!(codes(&video("renders/a.mp4", "h264")).is_empty());
}

#[test]
fn preflight_measures_the_thumbnail_on_disk_not_the_claimed_size() {
    let ctx = context("settings-cover-disk", vec![]);
    let mut media = media_file(&ctx, "renders/short.mp4", b"abcdefgh");
    std::fs::write(
        ctx.workspace.join("renders/big.png"),
        vec![0u8; 2 * 1024 * 1024 + 1],
    )
    .expect("cover");
    crate::studio::util::set(&mut media, "cover_path", s("renders/big.png"));
    crate::studio::util::set(&mut media, "cover_size_bytes", u(1000));
    let found: Vec<String> = ctx
        .service
        .collect_violations(&item("youtube_short", title_copy(), media.clone()))
        .into_iter()
        .map(|v| v.code)
        .collect();
    assert!(
        found.contains(&"thumbnail_too_large".to_string()),
        "{found:?}"
    );
    crate::studio::util::set(&mut media, "cover_path", s("renders/gone.png"));
    let found: Vec<String> = ctx
        .service
        .collect_violations(&item("youtube_short", title_copy(), media))
        .into_iter()
        .map(|v| v.code)
        .collect();
    assert!(
        found.contains(&"thumbnail_file_missing".to_string()),
        "{found:?}"
    );
}

// ---- normalization and hash --------------------------------------------

fn fresh_plan(ctx: &TestContext) -> String {
    let body = obj(vec![("campaign", obj(vec![("name", s("Settings"))]))]);
    let plan = ctx.service.create_plan(&body).expect("plan");
    plan.get("plan_id")
        .and_then(Json::as_str)
        .expect("id")
        .to_string()
}

#[test]
fn normalization_accepts_platform_settings_and_rejects_bad_types() {
    let ctx = context("settings-normalize", vec![]);
    let plan = fresh_plan(&ctx);
    let tiktok = |flag: Json| obj(vec![("allow_duet", flag)]);
    let body = |copy: Vec<(&str, Json)>, media: Vec<(&str, Json)>| {
        obj(vec![
            ("platform", s("tiktok_video")),
            ("copy", obj(copy)),
            ("media", obj(media)),
        ])
    };
    let good = body(
        vec![
            ("tags", Json::Array(vec![s("a")])),
            ("share_to_feed", Json::from(true)),
            ("tiktok", tiktok(Json::from(true))),
        ],
        vec![
            ("cover_offset_ms", u(10)),
            ("video_codec", s("h264")),
            ("cover_public_url", s("https://cdn.example.com/c.jpg")),
        ],
    );
    assert!(ctx.service.add_item(&plan, &good).is_ok());
    for bad in [
        body(vec![("share_to_feed", s("yes"))], vec![]),
        body(vec![("tiktok", tiktok(s("no")))], vec![]),
        body(vec![("tags", s("not-an-array"))], vec![]),
        body(vec![], vec![("cover_offset_ms", s("x"))]),
        body(
            vec![],
            vec![("cover_public_url", s("http://cdn.example.com/c.jpg"))],
        ),
    ] {
        assert!(ctx.service.add_item(&plan, &bad).is_err(), "{bad}");
    }
}

fn hash_item(copy: Json) -> Json {
    obj(vec![
        ("item_id", s("item_1")),
        ("platform", s("youtube_short")),
        ("publish_mode", s("dry_run")),
        ("copy", copy),
        ("media", vertical(vec![])),
    ])
}

#[test]
fn content_hash_is_stable_without_platform_settings_and_changes_with_them() {
    let plain = hash_item(obj(vec![("title", s("Launch"))]));
    assert_eq!(compute_content_hash(&plain), GOLDEN_PLAIN_HASH);
    let with_tags = hash_item(obj(vec![
        ("title", s("Launch")),
        ("tags", Json::Array(vec![s("a")])),
    ]));
    assert_ne!(compute_content_hash(&with_tags), GOLDEN_PLAIN_HASH);
    let with_cover = obj(vec![
        ("item_id", s("item_1")),
        ("platform", s("youtube_short")),
        ("publish_mode", s("dry_run")),
        ("copy", obj(vec![("title", s("Launch"))])),
        ("media", vertical(vec![("cover_offset_ms", u(5))])),
    ]);
    assert_ne!(compute_content_hash(&with_cover), GOLDEN_PLAIN_HASH);
}

const GOLDEN_PLAIN_HASH: &str =
    "sha256:c68b0c1adb9361ff9750dc326c80a2118bdde91a61e0813c1bd7842f02ab9d97";
