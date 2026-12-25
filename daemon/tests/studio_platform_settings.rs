//! Platform settings over the real Creator Studio HTTP routes: the exact
//! PATCH bodies the desktop drawer builds, approval reset, on-disk thumbnail
//! checks and the single-image Instagram platform.

#[path = "support/mod.rs"]
mod support;

#[path = "studio_support/mod.rs"]
mod studio;

use hutch_daemon::json::Json;
use studio::{
    Harness, action, add_vertical_short, create_plan, field_str, find_item, item_id, patch_json,
    plan_id, post_json, publish_ready, read_plan,
};

const THUMBNAIL_LIMIT: usize = 2 * 1024 * 1024;

fn media_with(base: &Json, extra: Vec<(&str, Json)>) -> Json {
    let mut fields: Vec<(&str, Json)> = base
        .as_object()
        .expect("media object")
        .iter()
        .filter(|(key, _)| !extra.iter().any(|(name, _)| name == key))
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    fields.extend(extra);
    Json::object(fields)
}

fn violation_codes(report: &Json) -> Vec<String> {
    report
        .get("violations")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.get("code").and_then(Json::as_str).map(str::to_string))
        .collect()
}

fn youtube_copy(extra: Vec<(&str, Json)>) -> Json {
    let mut fields = vec![
        ("title", Json::string("Launch")),
        ("description", Json::string("Behind the build")),
        ("hashtags", Json::Array(vec![Json::string("#studio")])),
    ];
    fields.extend(extra);
    Json::object(fields)
}

fn youtube_patch_with_big_cover(base: &Json) -> Json {
    Json::object(vec![
        (
            "copy",
            youtube_copy(vec![
                ("privacy", Json::string("unlisted")),
                ("category_id", Json::string("24")),
                (
                    "tags",
                    Json::Array(vec![Json::string("studio"), Json::string("launch")]),
                ),
            ]),
        ),
        (
            "media",
            media_with(
                base,
                vec![("cover_path", Json::string("renders/thumb.png"))],
            ),
        ),
    ])
}

#[test]
fn settings_patch_resets_approval_and_preflight_measures_the_cover_on_disk() {
    let harness = Harness::new("studio-settings-cover");
    let plan = create_plan(harness.port, "Settings", "prompt", 900);
    let pid = plan_id(&plan);
    let iid = item_id(&add_vertical_short(&harness, &pid, "Launch", None));
    publish_ready(&harness, &pid, &iid, "2099-01-01T00:00:00Z");
    let approved = read_plan(&harness, &pid);
    assert_eq!(field_str(find_item(&approved, &iid), "state"), "scheduled");

    harness.write_file("renders/thumb.png", &vec![7u8; THUMBNAIL_LIMIT + 1]);
    let base = find_item(&approved, &iid)
        .get("media")
        .expect("media")
        .clone();
    let path = format!("/v1/studio/plans/{pid}/items/{iid}");
    let (status, item) = patch_json(harness.port, &path, &youtube_patch_with_big_cover(&base));
    assert_eq!(status, 200, "{item}");
    assert_eq!(field_str(&item, "state"), "draft", "{item}");
    assert_ne!(
        item.get("approval")
            .and_then(|a| a.get("state"))
            .and_then(Json::as_str),
        Some("approved")
    );

    let (status, report) = action(harness.port, &pid, &iid, "validate", &Json::object(vec![]));
    assert_eq!(status, 200, "{report}");
    assert!(
        violation_codes(&report).contains(&"thumbnail_too_large".to_string()),
        "{report}"
    );

    harness.write_file("renders/thumb.png", &vec![7u8; 4096]);
    let (_, report) = action(harness.port, &pid, &iid, "validate", &Json::object(vec![]));
    assert_eq!(
        report.get("valid").and_then(Json::as_bool),
        Some(true),
        "{report}"
    );
}

#[test]
fn a_missing_thumbnail_file_is_reported_instead_of_trusted() {
    let harness = Harness::new("studio-settings-missing-cover");
    let plan = create_plan(harness.port, "Settings", "prompt", 900);
    let pid = plan_id(&plan);
    let iid = item_id(&add_vertical_short(&harness, &pid, "Launch", None));
    let base = find_item(&read_plan(&harness, &pid), &iid)
        .get("media")
        .expect("media")
        .clone();
    let claimed = media_with(
        &base,
        vec![
            ("cover_path", Json::string("renders/nowhere.png")),
            ("cover_size_bytes", Json::from(10u64)),
        ],
    );
    let path = format!("/v1/studio/plans/{pid}/items/{iid}");
    let (status, item) = patch_json(harness.port, &path, &Json::object(vec![("media", claimed)]));
    assert_eq!(status, 200, "{item}");
    let (_, report) = action(harness.port, &pid, &iid, "validate", &Json::object(vec![]));
    assert!(
        violation_codes(&report).contains(&"thumbnail_file_missing".to_string()),
        "{report}"
    );
}

fn reel_patch(base: &Json) -> Json {
    Json::object(vec![
        ("platform", Json::string("instagram_reel")),
        (
            "copy",
            Json::object(vec![
                ("description", Json::string("Reel")),
                ("share_to_feed", Json::from(false)),
            ]),
        ),
        (
            "media",
            media_with(
                base,
                vec![
                    ("cover_offset_ms", Json::from(17_000u64)),
                    (
                        "cover_public_url",
                        Json::string("https://cdn.example.com/cover.jpg"),
                    ),
                ],
            ),
        ),
    ])
}

fn tiktok_patch(base: &Json) -> Json {
    Json::object(vec![
        ("platform", Json::string("tiktok_video")),
        ("publish_mode", Json::string("direct")),
        (
            "copy",
            Json::object(vec![
                ("title", Json::string("POV")),
                ("privacy_level", Json::string("SELF_ONLY")),
                (
                    "tiktok",
                    Json::object(vec![
                        ("allow_comments", Json::from(true)),
                        ("allow_duet", Json::from(false)),
                    ]),
                ),
            ]),
        ),
        (
            "media",
            media_with(base, vec![("video_codec", Json::string("h264"))]),
        ),
    ])
}

fn bad_settings_patches(base: &Json) -> Vec<Json> {
    vec![
        Json::object(vec![(
            "copy",
            Json::object(vec![("share_to_feed", Json::string("yes"))]),
        )]),
        Json::object(vec![(
            "copy",
            Json::object(vec![(
                "tiktok",
                Json::object(vec![("allow_duet", Json::string("no"))]),
            )]),
        )]),
        Json::object(vec![(
            "media",
            media_with(
                base,
                vec![(
                    "cover_public_url",
                    Json::string("http://cdn.example.com/c.jpg"),
                )],
            ),
        )]),
        Json::object(vec![(
            "copy",
            Json::object(vec![("not_a_setting", Json::from(1u64))]),
        )]),
    ]
}

#[test]
fn drawer_payloads_for_instagram_and_tiktok_are_accepted_and_bad_types_refused() {
    let harness = Harness::new("studio-settings-platforms");
    let plan = create_plan(harness.port, "Settings", "prompt", 900);
    let pid = plan_id(&plan);
    let iid = item_id(&add_vertical_short(&harness, &pid, "Launch", None));
    let base = find_item(&read_plan(&harness, &pid), &iid)
        .get("media")
        .expect("media")
        .clone();
    let path = format!("/v1/studio/plans/{pid}/items/{iid}");

    let (status, item) = patch_json(harness.port, &path, &reel_patch(&base));
    assert_eq!(status, 200, "{item}");
    assert_eq!(field_str(&item, "platform"), "instagram_reel");

    let (status, item) = patch_json(harness.port, &path, &tiktok_patch(&base));
    assert_eq!(status, 200, "{item}");
    let (_, report) = action(harness.port, &pid, &iid, "validate", &Json::object(vec![]));
    assert_eq!(
        report.get("valid").and_then(Json::as_bool),
        Some(true),
        "{report}"
    );

    for bad in bad_settings_patches(&base) {
        let (status, body) = patch_json(harness.port, &path, &bad);
        assert_eq!(status, 400, "{bad} -> {body}");
    }
}

#[test]
fn single_image_alias_is_stored_canonically_and_needs_exactly_one_slide() {
    let harness = Harness::new("studio-settings-image");
    let plan = create_plan(harness.port, "Settings", "prompt", 900);
    let pid = plan_id(&plan);
    let items = format!("/v1/studio/plans/{pid}/items");
    let body = |slides: Vec<&str>| {
        Json::object(vec![
            ("platform", Json::string("single_image")),
            ("publish_mode", Json::string("dry_run")),
            (
                "copy",
                Json::object(vec![("description", Json::string("One image"))]),
            ),
            (
                "media",
                Json::object(vec![(
                    "slides",
                    Json::Array(slides.into_iter().map(Json::string).collect()),
                )]),
            ),
        ])
    };
    let (status, one) = post_json(harness.port, &items, &body(vec!["slides/one.png"]));
    assert_eq!(status, 201, "{one}");
    assert_eq!(field_str(&one, "platform"), "instagram_image");
    let (_, report) = action(
        harness.port,
        &pid,
        &item_id(&one),
        "validate",
        &Json::object(vec![]),
    );
    assert!(
        !violation_codes(&report).contains(&"slide_count_out_of_range".to_string()),
        "{report}"
    );

    let (status, two) = post_json(
        harness.port,
        &items,
        &body(vec!["slides/one.png", "slides/two.png"]),
    );
    assert_eq!(status, 201, "{two}");
    let (_, report) = action(
        harness.port,
        &pid,
        &item_id(&two),
        "validate",
        &Json::object(vec![]),
    );
    assert!(
        violation_codes(&report).contains(&"slide_count_out_of_range".to_string()),
        "{report}"
    );
}
