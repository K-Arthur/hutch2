#[path = "support/mod.rs"]
mod support;

#[path = "studio_support/mod.rs"]
mod studio;

use hutch_daemon::json::Json;
use studio::{
    Harness, action, add_vertical_short, create_plan, delete_json, field_str, get_json, item_id,
    patch_json, plan_id, post_json,
};

fn plan_body(name: &str) -> Json {
    Json::object(vec![(
        "campaign",
        Json::object(vec![
            ("name", Json::string(name)),
            ("brief", Json::string("launch")),
        ]),
    )])
}

fn violation_codes(report: &Json) -> Vec<&str> {
    report
        .get("violations")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.get("code").and_then(Json::as_str))
        .collect()
}

fn item_body(platform: &str, copy: Json, media: Json) -> Json {
    Json::object(vec![
        ("platform", Json::string(platform)),
        ("publish_mode", Json::string("dry_run")),
        ("copy", copy),
        ("media", media),
    ])
}

#[test]
fn plan_crud_round_trip() {
    let harness = Harness::new("studio-crud");
    let (status, plan) = post_json(
        harness.port,
        "/v1/studio/plans",
        &plan_body("Product Launch"),
    );
    assert_eq!(status, 201, "{plan}");
    let id = plan_id(&plan);
    assert_eq!(field_str(&plan, "schema_version"), "1.0.0");
    assert_eq!(
        plan.get("schedule_policy")
            .and_then(|p| p.get("missed"))
            .and_then(Json::as_str),
        Some("prompt")
    );
    let (status, list) = get_json(harness.port, "/v1/studio/plans");
    assert_eq!(status, 200, "{list}");
    assert_eq!(list.as_array().map(<[Json]>::len), Some(1));
    let campaign = Json::object(vec![
        ("name", Json::string("Renamed")),
        ("brief", Json::string("v2")),
    ]);
    let (status, updated) = patch_json(
        harness.port,
        &format!("/v1/studio/plans/{id}"),
        &Json::object(vec![("campaign", campaign)]),
    );
    assert_eq!(status, 200, "{updated}");
    assert_eq!(
        updated
            .get("campaign")
            .and_then(|c| c.get("name"))
            .and_then(Json::as_str),
        Some("Renamed")
    );
    let (status, deleted_plan) = delete_json(harness.port, &format!("/v1/studio/plans/{id}"));
    assert_eq!(status, 200, "{deleted_plan}");
    let (status, _) = get_json(harness.port, &format!("/v1/studio/plans/{id}"));
    assert_eq!(status, 404);
}

#[test]
fn item_crud_round_trip() {
    let harness = Harness::new("studio-item-crud");
    let plan = create_plan(harness.port, "Items", "prompt", 900);
    let id = plan_id(&plan);
    let media = harness.media("renders/cut.mp4", b"video-bytes", 1080, 1920, 34_000_000);
    let body = item_body(
        "youtube_short",
        Json::object(vec![("title", Json::string("Launch cut"))]),
        media,
    );
    let (status, item) = post_json(harness.port, &format!("/v1/studio/plans/{id}/items"), &body);
    assert_eq!(status, 201, "{item}");
    let iid = item_id(&item);
    assert_eq!(field_str(&item, "state"), "draft");
    let (status, fetched) = get_json(harness.port, &format!("/v1/studio/plans/{id}/items/{iid}"));
    assert_eq!(status, 200, "{fetched}");
    assert_eq!(field_str(&fetched, "item_id"), iid);
    let copy = Json::object(vec![("title", Json::string("Updated title"))]);
    let (status, patched) = patch_json(
        harness.port,
        &format!("/v1/studio/plans/{id}/items/{iid}"),
        &Json::object(vec![("copy", copy)]),
    );
    assert_eq!(status, 200, "{patched}");
    assert_eq!(
        patched
            .get("copy")
            .and_then(|c| c.get("title"))
            .and_then(Json::as_str),
        Some("Updated title")
    );
    let (status, deleted) =
        delete_json(harness.port, &format!("/v1/studio/plans/{id}/items/{iid}"));
    assert_eq!(status, 200, "{deleted}");
}

#[test]
fn idea_to_draft_and_review_gates_validation() {
    let harness = Harness::new("studio-flow");
    let plan = create_plan(harness.port, "Flow", "prompt", 900);
    let id = plan_id(&plan);
    let media = harness.media("renders/flow.mp4", b"video", 1080, 1920, 20_000_000);
    let body = Json::object(vec![
        ("platform", Json::string("youtube_short")),
        ("state", Json::string("idea")),
        (
            "copy",
            Json::object(vec![("title", Json::string("Idea first"))]),
        ),
        ("media", media),
    ]);
    let (status, item) = post_json(harness.port, &format!("/v1/studio/plans/{id}/items"), &body);
    assert_eq!(status, 201, "{item}");
    let iid = item_id(&item);
    let (status, draft) = action(harness.port, &id, &iid, "draft", &Json::object(vec![]));
    assert_eq!(status, 200, "{draft}");
    assert_eq!(field_str(&draft, "state"), "draft");
    let (status, validated) = action(harness.port, &id, &iid, "validate", &Json::object(vec![]));
    assert_eq!(status, 200, "{validated}");
    assert_eq!(
        validated.get("valid").and_then(Json::as_bool),
        Some(true),
        "{validated}"
    );
    let (status, reviewed) = action(harness.port, &id, &iid, "submit", &Json::object(vec![]));
    assert_eq!(status, 200, "{reviewed}");
    assert_eq!(field_str(&reviewed, "state"), "review");
    let (status, scheduled) = action(
        harness.port,
        &id,
        &iid,
        "schedule",
        &Json::object(vec![(
            "scheduled_for",
            Json::string("2026-12-28T17:00:00Z"),
        )]),
    );
    assert_eq!(status, 200, "{scheduled}");
    assert_eq!(field_str(&scheduled, "state"), "scheduled");
    let hash = field_str(&scheduled, "content_hash");
    assert!(hash.starts_with("sha256:") && hash.len() == 71, "{hash}");
}

#[test]
fn approval_binds_hash_and_edit_reverts_to_draft() {
    let harness = Harness::new("studio-approval");
    let plan = create_plan(harness.port, "Approval", "prompt", 900);
    let id = plan_id(&plan);
    let short = add_vertical_short(&harness, &id, "Approval cut", Some("2026-12-28T17:00:00Z"));
    let iid = item_id(&short);
    studio::publish_ready(&harness, &id, &iid, "2026-12-28T17:00:00Z");
    let (_, approved) = get_json(harness.port, &format!("/v1/studio/plans/{id}/items/{iid}"));
    let approval = approved.get("approval").expect("approval");
    assert_eq!(
        approval.get("state").and_then(Json::as_str),
        Some("approved")
    );
    assert_eq!(
        approval.get("bound_hash").and_then(Json::as_str),
        approved.get("content_hash").and_then(Json::as_str)
    );
    let (status, edited) = patch_json(
        harness.port,
        &format!("/v1/studio/plans/{id}/items/{iid}"),
        &Json::object(vec![(
            "copy",
            Json::object(vec![("title", Json::string("Changed after approval"))]),
        )]),
    );
    assert_eq!(status, 200, "{edited}");
    assert_eq!(field_str(&edited, "state"), "draft");
    assert_eq!(edited.get("content_hash"), Some(&Json::Null));
    assert_eq!(
        edited
            .get("approval")
            .and_then(|a| a.get("state"))
            .and_then(Json::as_str),
        Some("pending")
    );
    let (status, blocked) = action(harness.port, &id, &iid, "publish", &Json::object(vec![]));
    assert_eq!(status, 409, "{blocked}");
    assert_eq!(field_str(&blocked, "code"), "invalid_state");
}

#[test]
fn constraint_validation_catches_copy_and_media_limits() {
    let harness = Harness::new("studio-constraints");
    let plan = create_plan(harness.port, "Limits", "prompt", 900);
    let id = plan_id(&plan);
    let (status, platforms) = get_json(harness.port, "/v1/studio/platforms");
    assert_eq!(status, 200, "{platforms}");
    assert!(platforms.as_array().is_some_and(|items| items.len() == 10));
    let wide = harness.media("renders/wide.mp4", b"wide", 1920, 1080, 200_000_000);
    let bad_body = Json::object(vec![
        ("platform", Json::string("youtube_short")),
        (
            "copy",
            Json::object(vec![
                ("title", Json::string("x".repeat(101))),
                (
                    "hashtags",
                    Json::Array((0..51).map(|i| Json::string(format!("tag{i}"))).collect()),
                ),
            ]),
        ),
        ("media", wide),
    ]);
    let (status, item) = post_json(
        harness.port,
        &format!("/v1/studio/plans/{id}/items"),
        &bad_body,
    );
    assert_eq!(status, 201, "{item}");
    let iid = item_id(&item);
    let (status, report) = action(harness.port, &id, &iid, "validate", &Json::object(vec![]));
    assert_eq!(status, 200, "{report}");
    assert_eq!(report.get("valid").and_then(Json::as_bool), Some(false));
    let codes = violation_codes(&report);
    for code in [
        "title_too_long",
        "too_many_hashtags",
        "duration_out_of_range",
        "aspect_ratio_invalid",
    ] {
        assert!(codes.contains(&code), "missing {code} in {codes:?}");
    }
    let (status, rejected) = action(harness.port, &id, &iid, "submit", &Json::object(vec![]));
    assert_eq!(status, 422, "{rejected}");
    assert_eq!(field_str(&rejected, "code"), "constraints_failed");
}

#[test]
fn carousel_and_text_constraints_enforced() {
    let harness = Harness::new("studio-carousel");
    let plan = create_plan(harness.port, "Carousel", "prompt", 900);
    let id = plan_id(&plan);
    let slides = Json::object(vec![(
        "slides",
        Json::Array(vec![
            Json::string("slides/one.png"),
            Json::string("slides/two.jpg"),
        ]),
    )]);
    let body = item_body(
        "tiktok_carousel",
        Json::object(vec![("description", Json::string("slides"))]),
        slides.clone(),
    );
    let (status, item) = post_json(harness.port, &format!("/v1/studio/plans/{id}/items"), &body);
    assert_eq!(status, 201, "{item}");
    let iid = item_id(&item);
    let (status, report) = action(harness.port, &id, &iid, "validate", &Json::object(vec![]));
    assert_eq!(status, 200, "{report}");
    let codes = violation_codes(&report);
    assert!(codes.contains(&"slide_format_invalid"), "{codes:?}");
    let thread = Json::object(vec![(
        "thread",
        Json::Array(vec![Json::string("y".repeat(281))]),
    )]);
    let body = item_body("x_post", thread, Json::Null);
    let (status, post) = post_json(harness.port, &format!("/v1/studio/plans/{id}/items"), &body);
    assert_eq!(status, 201, "{post}");
    let pid = item_id(&post);
    let (_, report) = action(harness.port, &id, &pid, "validate", &Json::object(vec![]));
    let codes = violation_codes(&report);
    assert!(codes.contains(&"thread_item_too_long"), "{codes:?}");
    let escape = Json::object(vec![
        ("platform", Json::string("x_post")),
        ("copy", Json::object(vec![("text", Json::string("hello"))])),
        (
            "media",
            Json::object(vec![("cover_path", Json::string("../escape.jpg"))]),
        ),
    ]);
    let (status, bad) = post_json(
        harness.port,
        &format!("/v1/studio/plans/{id}/items"),
        &escape,
    );
    assert_eq!(status, 400, "{bad}");
}
