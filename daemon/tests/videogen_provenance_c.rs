//! Integration tests for Creator Mode Upgrade C timeline B-roll insertion,
//! automatic `altered_or_synthetic_content` propagation across Studio plans,
//! validators, YouTube/Instagram/TikTok publishers, and Export Bundles.

#[path = "media_support/mod.rs"]
mod media_support;
mod support;
#[path = "videogen_upgrade_c_support/mod.rs"]
mod vg;

use std::path::{Path, PathBuf};

use hutch_daemon::json::Json;
use hutch_daemon::sha256::sha256_hex;
use hutch_daemon::studio::platform::{Platform, validate_item};
use hutch_daemon::studio::publisher::{
    PublishRequest, PublisherAccount, TokenBundle, select_publisher, write_bundle,
};
use hutch_daemon::studio::videogen::store as vg_store;

use support::TestDir;
use vg::replies::{tiktok_creator_info, tiktok_done, tiktok_init};
use vg::{MockHttp, MockReply};

const FAKE_MP4: &[u8] = b"\x00\x00\x00\x18ftypmp42\xfe\xff\x01\x02BROLL";

fn seed_completed_job(app_data: &Path, job_id: &str) {
    let clip_path = app_data
        .join("media/videogen/cache")
        .join(job_id)
        .join("clip.mp4");
    std::fs::create_dir_all(clip_path.parent().expect("parent")).expect("mkdir");
    std::fs::write(&clip_path, FAKE_MP4).expect("clip");
    let prov = Json::object(vec![
        ("synthetic_media", Json::from(true)),
        ("provider", Json::string("xai")),
        ("model", Json::string("grok-imagine-video-1.5-lite")),
        ("prompt_hash", Json::string(sha256_hex(b"demo"))),
    ]);
    let job = Json::object(vec![
        ("schema_version", Json::string(vg_store::SCHEMA_VERSION)),
        ("job_id", Json::string(job_id)),
        ("state", Json::string("completed")),
        ("asset_path", Json::string(clip_path.to_string_lossy())),
        ("width", Json::from(854u64)),
        ("height", Json::from(480u64)),
        ("duration_s", Json::from(5.0)),
        ("provenance", prov),
    ]);
    vg_store::save_job(app_data, &job).expect("save job");
}

#[test]
fn timeline_broll_insert_and_plan_auto_propagation() {
    let harness = media_support::Harness::new("vg-tl-prov");
    harness.write_file("clip_a.mp4", FAKE_MP4);
    seed_completed_job(&harness.app_data, "vgen_demo_01");
    let project = media_support::create_project(&harness, &["clip_a.mp4"]);
    let pid = media_support::project_id(&project);
    let fps = project
        .get("canvas")
        .and_then(|c| c.get("fps"))
        .and_then(Json::as_str)
        .unwrap_or("30/1");
    let overlay = post_insert(&harness, &pid, "b_roll");
    assert_eq!(
        overlay.get("synthetic_media").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(overlay.get("matched_fps").and_then(Json::as_str), Some(fps));
    assert_eq!(
        overlay.get("loudness_target_lufs").and_then(Json::as_f64),
        Some(-14.0)
    );
    assert_eq!(overlay.get("gain_db").and_then(Json::as_f64), Some(-18.0));

    let rescue = post_insert(&harness, &pid, "jump_cut_rescue");
    assert_eq!(rescue.get("gain_db").and_then(Json::as_f64), Some(0.0));
    let meta = rescue.get("project").and_then(|p| p.get("metadata"));
    assert_eq!(
        meta.and_then(|m| m.get("synthetic_media"))
            .and_then(Json::as_bool),
        Some(true)
    );

    assert_plan_auto_stamp(&harness, &pid);
    assert_strip_rejected();
}

fn post_insert(harness: &media_support::Harness, project_id: &str, slot: &str) -> Json {
    let body = Json::object(vec![
        ("project_id", Json::string(project_id)),
        ("slot_kind", Json::string(slot)),
    ]);
    let (status, out) = media_support::post_json(
        harness.port,
        "/v1/studio/videogen/jobs/vgen_demo_01/insert",
        &body.to_string(),
    );
    assert_eq!(status, 200, "insert {slot}: {out}");
    out
}

fn assert_plan_auto_stamp(harness: &media_support::Harness, project_id: &str) {
    let campaign = Json::object(vec![("name", Json::string("Synthetic campaign"))]);
    let (status, plan) = media_support::post_json(
        harness.port,
        "/v1/studio/plans",
        &Json::object(vec![("campaign", campaign)]).to_string(),
    );
    assert_eq!(status, 201, "create plan: {plan}");
    let plan_id = plan.get("plan_id").and_then(Json::as_str).expect("plan_id");
    let body = Json::object(vec![
        ("platform", Json::string("youtube_short")),
        ("publish_mode", Json::string("dry_run")),
        (
            "copy",
            Json::object(vec![("title", Json::string("Synthetic cut"))]),
        ),
        (
            "media",
            Json::object(vec![
                ("source_project_id", Json::string(project_id)),
                ("path", Json::string("clip_a.mp4")),
            ]),
        ),
    ]);
    let path = format!("/v1/studio/plans/{plan_id}/items");
    let (status, item) = media_support::post_json(harness.port, &path, &body.to_string());
    assert_eq!(status, 201, "add item: {item}");
    let mf = item
        .get("media")
        .and_then(|m| m.get("altered_or_synthetic_content"));
    let cf = item
        .get("copy")
        .and_then(|c| c.get("altered_or_synthetic_content"));
    assert_eq!(mf.and_then(Json::as_bool), Some(true));
    assert_eq!(cf.and_then(Json::as_bool), Some(true));
}

fn assert_strip_rejected() {
    for platform in ["youtube_short", "instagram_reel", "tiktok_video"] {
        let copy = Json::object(vec![
            ("title", Json::string("Attempt strip")),
            ("altered_or_synthetic_content", Json::from(false)),
        ]);
        let media = Json::object(vec![
            ("altered_or_synthetic_content", Json::from(true)),
            ("width", Json::from(1080u64)),
            ("height", Json::from(1920u64)),
            ("duration_us", Json::from(10_000_000u64)),
        ]);
        let item = Json::object(vec![
            ("platform", Json::string(platform)),
            ("copy", copy),
            ("media", media),
        ]);
        let hit = validate_item(&item)
            .into_iter()
            .any(|v| v.code == "synthetic_disclosure_required");
        assert!(hit, "{platform} must reject stripping");
    }
}

fn make_account() -> PublisherAccount {
    let token = TokenBundle {
        access_token: "tok".into(),
        refresh_token: None,
        token_type: Some("Bearer".into()),
        expires_at: None,
        refresh_expires_at: None,
        expires_in: None,
        refresh_expires_in: None,
        client_id: None,
        client_secret: None,
        external_account_id: Some("12345".into()),
        scopes: vec![],
    };
    PublisherAccount {
        account_id: "acct_1".into(),
        platform: "test".into(),
        handle: Some("@h".into()),
        external_account_id: Some("12345".into()),
        token: Some(token),
    }
}

fn pub_ctx<'a>(
    platform: Platform,
    mode: &'a str,
    key: &'a str,
    copy: &'a Json,
    media: &'a Json,
    paths: (&'a Path, &'a Path),
    account: &'a PublisherAccount,
) -> PublishRequest<'a> {
    PublishRequest {
        plan_id: "p",
        item_id: "i",
        platform,
        publish_mode: mode,
        idempotency_key: key,
        copy,
        media: Some(media),
        workspace: paths.0,
        app_data: paths.1,
        scheduled_for: None,
        account: Some(account),
    }
}

#[test]
fn publishers_and_export_bundle_emit_synthetic_disclosure() {
    let dir = TestDir::new("vg-pub-disc");
    let app_data = dir.app_data();
    let ws = dir.path().join("workspace");
    std::fs::create_dir_all(ws.join("renders")).expect("renders");
    std::fs::write(ws.join("renders/out.mp4"), FAKE_MP4).expect("mp4");
    let copy = Json::object(vec![
        ("title", Json::string("AI demo")),
        ("description", Json::string("Desc")),
        ("privacy_level", Json::string("SELF_ONLY")),
        ("altered_or_synthetic_content", Json::from(true)),
    ]);
    let media = Json::object(vec![
        ("path", Json::string("renders/out.mp4")),
        (
            "public_url",
            Json::string("https://cdn.example.com/out.mp4"),
        ),
        ("altered_or_synthetic_content", Json::from(true)),
    ]);
    let acct = make_account();
    let paths = (ws.as_path(), app_data.as_path());
    assert_youtube(&copy, &media, paths, &acct);
    assert_instagram(&copy, &media, paths, &acct);
    assert_tiktok(&copy, &media, paths, &acct);
    assert_export_bundle(&copy, &media, &ws);
}

fn assert_youtube(copy: &Json, media: &Json, paths: (&Path, &Path), acct: &PublisherAccount) {
    let loc = vec![("location", "https://www.googleapis.com/upload/yt/1")];
    let http = MockHttp::new(vec![
        MockReply::json_headers(200, loc, Json::Null),
        MockReply::json(200, Json::object(vec![("id", Json::string("yt_1"))])),
    ]);
    let req = pub_ctx(
        Platform::YouTubeShort,
        "direct",
        "k1",
        copy,
        media,
        paths,
        acct,
    );
    select_publisher(Platform::YouTubeShort, "direct")
        .unwrap()
        .publish(&req, http.as_ref())
        .unwrap();
    assert!(
        http.calls()[0]
            .body
            .contains("\"containsSyntheticMedia\":true")
    );
}

fn assert_instagram(copy: &Json, media: &Json, paths: (&Path, &Path), acct: &PublisherAccount) {
    let http = MockHttp::new(vec![
        MockReply::json(200, Json::object(vec![("id", Json::string("c_1"))])),
        MockReply::json(
            200,
            Json::object(vec![("status_code", Json::string("FINISHED"))]),
        ),
        MockReply::json(200, Json::object(vec![("id", Json::string("ig_1"))])),
    ]);
    let req = pub_ctx(
        Platform::InstagramReel,
        "direct",
        "k2",
        copy,
        media,
        paths,
        acct,
    );
    select_publisher(Platform::InstagramReel, "direct")
        .unwrap()
        .publish(&req, http.as_ref())
        .unwrap();
    assert!(http.calls()[0].body.contains("is_ai_generated=true"));
}

fn assert_tiktok(copy: &Json, media: &Json, paths: (&Path, &Path), acct: &PublisherAccount) {
    let tt = select_publisher(Platform::TikTokVideo, "direct").expect("tt");
    let direct = MockHttp::new(vec![
        tiktok_creator_info(),
        tiktok_init("tt_1", "https://open-upload.tiktokapis.com/u"),
        MockReply::json(200, Json::object(vec![])),
        tiktok_done(),
    ]);
    let req = pub_ctx(
        Platform::TikTokVideo,
        "direct",
        "k3",
        copy,
        media,
        paths,
        acct,
    );
    let rec = tt.publish(&req, direct.as_ref()).expect("tt direct");
    assert!(direct.calls()[1].body.contains("\"is_aigc\":true"));
    assert_eq!(
        rec.metadata.get("is_aigc").and_then(Json::as_bool),
        Some(true)
    );

    let inbox = MockHttp::new(vec![
        tiktok_creator_info(),
        tiktok_init("tt_in", "https://open-upload.tiktokapis.com/u2"),
        MockReply::json(200, Json::object(vec![])),
    ]);
    let ireq = pub_ctx(
        Platform::TikTokVideo,
        "inbox",
        "k4",
        copy,
        media,
        paths,
        acct,
    );
    let irec = tt.publish(&ireq, inbox.as_ref()).expect("tt inbox");
    let flag = irec
        .metadata
        .get("altered_or_synthetic_content")
        .and_then(Json::as_bool);
    assert_eq!(flag, Some(true));
    assert!(
        irec.metadata
            .get("handoff")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("AI-generated")
    );
}

fn assert_export_bundle(copy: &Json, media: &Json, ws: &Path) {
    let campaign = Json::object(vec![("name", Json::string("Upgrade C"))]);
    let plan = Json::object(vec![("campaign", campaign)]);
    let item = Json::object(vec![
        ("platform", Json::string("youtube_short")),
        ("copy", copy.clone()),
        ("media", media.clone()),
    ]);
    let bundle = write_bundle(&plan, &item, ws, &ws.join("exports")).expect("bundle");
    let dir = PathBuf::from(
        bundle
            .get("bundle_dir")
            .and_then(Json::as_str)
            .expect("dir"),
    );
    let meta = std::fs::read_to_string(dir.join("metadata.json")).expect("meta");
    assert!(meta.contains("\"altered_or_synthetic_content\":true"));
    let checklist = std::fs::read_to_string(dir.join("checklist.md")).expect("checklist");
    assert!(checklist.to_ascii_lowercase().contains("synthetic"));
}
