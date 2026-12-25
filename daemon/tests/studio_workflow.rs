#[path = "support/mod.rs"]
mod support;

#[path = "studio_support/mod.rs"]
mod studio;

use hutch_daemon::json::Json;
use studio::{
    Harness, add_vertical_short, create_plan, field_str, get_json, item_id, plan_id, post_json,
};

fn launch_workflow_body(digest: &str) -> Json {
    Json::object(vec![
        ("template", Json::string("launch_pipeline")),
        (
            "campaign",
            Json::object(vec![("name", Json::string("Launch"))]),
        ),
        (
            "source_asset",
            Json::object(vec![
                ("asset_id", Json::string("asset_long")),
                ("kind", Json::string("video")),
                ("path", Json::string("renders/launch.mp4")),
                ("sha256", Json::string(digest)),
                ("duration_us", Json::from(34_000_000u64)),
                ("width", Json::from(1080u64)),
                ("height", Json::from(1920u64)),
                ("file_size_bytes", Json::from(14u64)),
            ]),
        ),
        (
            "base_copy",
            Json::object(vec![
                (
                    "title",
                    Json::string("Product launch: the fix nobody noticed"),
                ),
                ("description", Json::string("d".repeat(400))),
                (
                    "hashtags",
                    Json::Array(vec![
                        Json::string("#launch"),
                        Json::string("#buildinpublic"),
                    ]),
                ),
            ]),
        ),
        (
            "platforms",
            Json::Array(vec![
                Json::string("youtube_short"),
                Json::string("instagram_reel"),
                Json::string("tiktok_video"),
                Json::string("x_post"),
            ]),
        ),
        (
            "schedule",
            Json::object(vec![
                ("start", Json::string("2026-12-28T17:00:00Z")),
                ("interval_seconds", Json::from(300u64)),
                ("timezone", Json::string("UTC")),
            ]),
        ),
    ])
}

fn assert_workflow_items(items: &[Json]) {
    assert_eq!(items.len(), 4);
    for (index, item) in items.iter().enumerate() {
        assert_eq!(field_str(item, "state"), "scheduled", "{item}");
        assert_eq!(
            item.get("valid").and_then(Json::as_bool),
            Some(true),
            "{item}"
        );
        assert_eq!(
            field_str(item, "scheduled_for"),
            format!("2026-12-28T17:{:02}:00Z", index * 5)
        );
    }
    let x_post = items
        .iter()
        .find(|i| field_str(i, "platform") == "x_post")
        .expect("x");
    let count = x_post
        .get("copy")
        .and_then(|c| c.get("text"))
        .and_then(Json::as_str)
        .map(|t| t.chars().count());
    assert_eq!(count, Some(280));
}
#[test]
fn workflow_derives_variants_and_schedules_pending_approval() {
    let harness = Harness::new("studio-workflow");
    let media = harness.media(
        "renders/launch.mp4",
        b"vertical-launch",
        1080,
        1920,
        34_000_000,
    );
    let digest = field_str(&media, "sha256").to_string();
    let body = launch_workflow_body(&digest);
    let (status, run) = post_json(harness.port, "/v1/studio/workflows/run", &body);
    assert_eq!(status, 201, "{run}");
    let id = field_str(&run, "plan_id").to_string();
    let items = run.get("items").and_then(Json::as_array).expect("items");
    assert_workflow_items(items);
    let (_, listings) = get_json(harness.port, "/v1/studio/workflows");
    assert_eq!(listings.as_array().map(<[Json]>::len), Some(4));
    let (status, plan) = get_json(harness.port, &format!("/v1/studio/plans/{id}"));
    assert_eq!(status, 200, "{plan}");
    assert_eq!(
        plan.get("workflow")
            .and_then(|w| w.get("valid_items"))
            .and_then(Json::as_u64),
        Some(4)
    );
}

fn dst_daily_workflow_body(media: &Json) -> Json {
    Json::object(vec![
        ("template", Json::string("launch_pipeline")),
        (
            "campaign",
            Json::object(vec![("name", Json::string("DST launch"))]),
        ),
        (
            "source_asset",
            Json::object(vec![
                ("asset_id", Json::string("asset_long")),
                ("kind", Json::string("video")),
                ("path", Json::string("renders/launch.mp4")),
                ("sha256", Json::string(field_str(media, "sha256"))),
                ("duration_us", Json::from(34_000_000u64)),
                ("width", Json::from(1080u64)),
                ("height", Json::from(1920u64)),
                ("file_size_bytes", Json::from(14u64)),
            ]),
        ),
        (
            "base_copy",
            Json::object(vec![
                ("title", Json::string("DST launch cut")),
                ("description", Json::string("Short vertical launch cut")),
            ]),
        ),
        (
            "platforms",
            Json::Array(vec![
                Json::string("youtube_short"),
                Json::string("instagram_reel"),
            ]),
        ),
        (
            "schedule",
            Json::object(vec![
                ("start", Json::string("2026-03-07T17:00:00Z")),
                ("interval_seconds", Json::from(86_400u64)),
                ("timezone", Json::string("America/Los_Angeles")),
            ]),
        ),
    ])
}

#[test]
fn workflow_daily_slots_keep_local_time_across_spring_forward() {
    let harness = Harness::new("studio-workflow-dst");
    let media = harness.media(
        "renders/launch.mp4",
        b"vertical-launch",
        1080,
        1920,
        34_000_000,
    );
    let body = dst_daily_workflow_body(&media);
    let (status, run) = post_json(harness.port, "/v1/studio/workflows/run", &body);
    assert_eq!(status, 201, "{run}");
    let items = run.get("items").and_then(Json::as_array).expect("items");
    assert_eq!(items.len(), 2, "{run}");
    assert_eq!(
        field_str(&items[0], "scheduled_for"),
        "2026-03-07T17:00:00Z"
    );
    assert_eq!(
        field_str(&items[1], "scheduled_for"),
        "2026-03-08T16:00:00Z"
    );
    assert_eq!(field_str(&items[1], "timezone"), "America/Los_Angeles");
}

#[test]
fn tools_catalog_and_export_bundle() {
    let harness = Harness::new("studio-tools");
    let (status, tools) = get_json(harness.port, "/v1/studio/tools");
    assert_eq!(status, 200, "{tools}");
    let list = tools.as_array().expect("tools");
    for name in [
        "studio_plan_create",
        "studio_item_add",
        "studio_variants_derive",
        "studio_item_validate",
        "studio_item_submit",
        "studio_item_schedule",
        "studio_item_approve",
        "studio_item_publish",
        "studio_export_bundle",
        "studio_workflow_run",
        "studio_account_connect",
    ] {
        assert!(
            list.iter().any(|t| field_str(t, "name") == name),
            "missing {name}"
        );
    }
    let empty = Json::object(vec![]);
    let (status, status_view) = post_json(harness.port, "/v1/studio/tools/studio_status", &empty);
    assert_eq!(status, 200, "{status_view}");
    assert_eq!(
        status_view.get("available").and_then(Json::as_bool),
        Some(true)
    );
    let plan = create_plan(harness.port, "Export Plan", "prompt", 900);
    let id = plan_id(&plan);
    let item = add_vertical_short(&harness, &id, "Export cut", None);
    let iid = item_id(&item);
    let args = Json::object(vec![
        ("plan_id", Json::string(&id)),
        ("item_id", Json::string(&iid)),
    ]);
    let (status, bundle) = post_json(harness.port, "/v1/studio/tools/studio_export_bundle", &args);
    assert_eq!(status, 200, "{bundle}");
    let dir = std::path::PathBuf::from(field_str(&bundle, "bundle_dir"));
    for name in [
        "video.mp4",
        "copy.txt",
        "captions.srt",
        "metadata.json",
        "checklist.md",
    ] {
        assert!(dir.join(name).is_file(), "missing {name}");
    }
    let manifest = std::fs::read_to_string(dir.join("manifest.sha256")).expect("manifest");
    assert!(manifest.contains("video.mp4"), "{manifest}");
}

#[test]
fn account_view_exposes_state_without_tokens() {
    let harness = Harness::new("studio-accounts");
    let account = Json::object(vec![
        ("platform", Json::string("youtube")),
        ("account_id", Json::string("acct_yt_1")),
        ("label", Json::string("YouTube main")),
        ("handle", Json::string("@hutchstudio")),
    ]);
    let (status, connected) = post_json(harness.port, "/v1/studio/accounts", &account);
    assert_eq!(status, 200, "{connected}");
    assert_eq!(field_str(&connected, "expiry_state"), "not_stored");
    assert!(connected.get("token_ref").is_none());
    let (status, listed) = get_json(harness.port, "/v1/studio/accounts");
    assert_eq!(status, 200, "{listed}");
    assert_eq!(listed.as_array().map(<[Json]>::len), Some(1));
}
