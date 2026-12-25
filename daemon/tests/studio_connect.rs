//! Pre-flight, media staging and Creator Studio settings over the real HTTP
//! routes the desktop and TUI call.

#[path = "support/mod.rs"]
mod support;

#[path = "studio_support/mod.rs"]
mod studio;

use hutch_daemon::json::Json;
use studio::{
    Harness, add_vertical_short, create_plan, delete_json, get_json, item_id, patch_json, plan_id,
    post_json, request,
};

const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";

fn rows(report: &Json) -> Vec<(String, String)> {
    report
        .get("checks")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .map(|row| {
            let text = |key| {
                row.get(key)
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            (text("id"), text("status"))
        })
        .collect()
}

fn status_of(report: &Json, id: &str) -> String {
    rows(report)
        .into_iter()
        .find(|(name, _)| name == id)
        .map(|(_, status)| status)
        .unwrap_or_default()
}

#[test]
fn preflight_endpoint_reports_rows_without_changing_the_item() {
    let harness = Harness::new("studio-preflight");
    let plan = create_plan(harness.port, "Preflight", "prompt", 900);
    let pid = plan_id(&plan);
    let iid = item_id(&add_vertical_short(&harness, &pid, "Launch", None));
    let before = std::fs::read_to_string(harness.plan_file(&pid)).expect("plan");
    let path = format!("/v1/studio/plans/{pid}/items/{iid}/preflight");
    let (status, report) = get_json(harness.port, &path);
    assert_eq!(status, 200, "{report}");
    assert_eq!(
        report.get("item_id").and_then(Json::as_str),
        Some(iid.as_str())
    );
    assert_eq!(status_of(&report, "duration"), "pass");
    assert_eq!(status_of(&report, "aspect"), "pass");
    assert_eq!(status_of(&report, "loudness"), "warn");
    assert_eq!(status_of(&report, "account"), "pass");
    assert_eq!(report.get("blocked").and_then(Json::as_bool), Some(false));
    let after = std::fs::read_to_string(harness.plan_file(&pid)).expect("plan");
    assert_eq!(before, after, "pre-flight must be read-only");
    let (missing, _) = get_json(
        harness.port,
        &format!("/v1/studio/plans/{pid}/items/nope/preflight"),
    );
    assert_eq!(missing, 404);
    let (wrong_method, _) = post_json(harness.port, &path, &Json::object(vec![]));
    assert_eq!(wrong_method, 404);
}

#[test]
fn preflight_blocks_direct_instagram_posts_until_staging_exists() {
    let harness = Harness::new("studio-preflight-ig");
    let plan = create_plan(harness.port, "IG", "prompt", 900);
    let pid = plan_id(&plan);
    let media = harness.media("renders/reel.mp4", b"reel", 1080, 1920, 20_000_000);
    let item = Json::object(vec![
        ("platform", Json::string("instagram_reel")),
        ("publish_mode", Json::string("direct")),
        ("account_id", Json::string("acct_ig")),
        (
            "copy",
            Json::object(vec![("description", Json::string("A reel"))]),
        ),
        ("media", media),
    ]);
    let (status, created) = post_json(
        harness.port,
        &format!("/v1/studio/plans/{pid}/items"),
        &item,
    );
    assert_eq!(status, 201, "{created}");
    let iid = item_id(&created);
    let (_, report) = get_json(
        harness.port,
        &format!("/v1/studio/plans/{pid}/items/{iid}/preflight"),
    );
    assert_eq!(status_of(&report, "staging"), "fail");
    assert_eq!(status_of(&report, "account"), "fail");
    assert_eq!(report.get("blocked").and_then(Json::as_bool), Some(true));
    let staging = Json::object(vec![
        ("tier", Json::string("s3")),
        (
            "endpoint",
            Json::string("https://acct.r2.cloudflarestorage.com"),
        ),
        ("bucket", Json::string("hutch-staging")),
        ("region", Json::string("auto")),
        ("access_key_id", Json::string("AKIAIOSFODNN7EXAMPLE")),
        ("secret_access_key", Json::string(SECRET)),
    ]);
    let (status, saved) = request(harness.port, "PUT", "/v1/studio/staging", &staging);
    assert_eq!(status, 200, "{saved}");
    assert!(!saved.to_string().contains(SECRET));
    let (_, report) = get_json(
        harness.port,
        &format!("/v1/studio/plans/{pid}/items/{iid}/preflight"),
    );
    assert_eq!(status_of(&report, "staging"), "pass");
}

#[test]
fn staging_routes_save_mask_and_clear_without_echoing_the_secret() {
    let harness = Harness::new("studio-staging-routes");
    let (status, empty) = get_json(harness.port, "/v1/studio/staging");
    assert_eq!(status, 200);
    assert_eq!(empty.get("tier").and_then(Json::as_str), Some("export"));
    let bad = Json::object(vec![(
        "endpoint",
        Json::string("http://insecure.example.com"),
    )]);
    let (status, problem) = request(harness.port, "PUT", "/v1/studio/staging", &bad);
    assert_eq!(status, 400, "{problem}");
    let good = Json::object(vec![
        (
            "endpoint",
            Json::string("https://s3.us-east-1.amazonaws.com"),
        ),
        ("bucket", Json::string("my-hutch-staging")),
        ("region", Json::string("us-east-1")),
        ("access_key_id", Json::string("AKIAIOSFODNN7EXAMPLE")),
        ("secret_access_key", Json::string(SECRET)),
    ]);
    let (status, saved) = request(harness.port, "PUT", "/v1/studio/staging", &good);
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved.get("key_present").and_then(Json::as_bool), Some(true));
    let (_, read) = get_json(harness.port, "/v1/studio/staging");
    assert!(!read.to_string().contains(SECRET), "{read}");
    let on_disk =
        std::fs::read_to_string(harness.app_data.join("studio/staging.json")).expect("config");
    assert!(!on_disk.contains(SECRET) && !on_disk.contains("AKIAIOSFODNN7EXAMPLE"));
    let (status, cleared) = delete_json(harness.port, "/v1/studio/staging");
    assert_eq!(status, 200, "{cleared}");
    let (_, after) = get_json(harness.port, "/v1/studio/staging");
    assert_eq!(after.get("tier").and_then(Json::as_str), Some("export"));
}

#[test]
fn settings_route_persists_the_tiktok_inbox_default_and_new_posts_follow_it() {
    let harness = Harness::new("studio-settings-routes");
    let (_, initial) = get_json(harness.port, "/v1/studio/settings");
    assert_eq!(
        initial.get("tiktok_inbox_default").and_then(Json::as_bool),
        Some(true)
    );
    let plan = create_plan(harness.port, "TT", "prompt", 900);
    let pid = plan_id(&plan);
    let media = harness.media("renders/tt.mp4", b"tt", 1080, 1920, 20_000_000);
    let body = Json::object(vec![
        ("platform", Json::string("tiktok_video")),
        (
            "copy",
            Json::object(vec![("description", Json::string("hi"))]),
        ),
        ("media", media),
    ]);
    let path = format!("/v1/studio/plans/{pid}/items");
    let (_, inbox) = post_json(harness.port, &path, &body);
    assert_eq!(
        inbox.get("publish_mode").and_then(Json::as_str),
        Some("inbox")
    );
    let off = Json::object(vec![("tiktok_inbox_default", Json::from(false))]);
    let (status, _) = patch_json(harness.port, "/v1/studio/settings", &off);
    assert_eq!(status, 200);
    let (_, direct) = post_json(harness.port, &path, &body);
    assert_eq!(
        direct.get("publish_mode").and_then(Json::as_str),
        Some("dry_run")
    );
}

/// Starts a YouTube sign-in and returns its attempt id, checking the 201 reply.
fn start_youtube_sign_in(harness: &Harness) -> String {
    let (status, started) = post_json(
        harness.port,
        "/v1/studio/oauth/youtube/start",
        &Json::object(vec![]),
    );
    assert_eq!(status, 201, "{started}");
    assert!(
        started
            .get("authorize_url")
            .and_then(Json::as_str)
            .is_some_and(|url| url.contains("accounts.google.com"))
    );
    started
        .get("attempt_id")
        .and_then(Json::as_str)
        .expect("attempt")
        .to_string()
}

fn assert_pending_then_cancel(harness: &Harness, attempt: &str) {
    let (_, pending) = get_json(
        harness.port,
        &format!("/v1/studio/oauth/attempts/{attempt}"),
    );
    assert_eq!(
        pending.get("status").and_then(Json::as_str),
        Some("pending")
    );
    assert!(!pending.to_string().contains("authorize_url"));
    let (status, cancelled) = post_json(
        harness.port,
        &format!("/v1/studio/oauth/attempts/{attempt}/cancel"),
        &Json::object(vec![]),
    );
    assert_eq!(status, 200, "{cancelled}");
    assert_eq!(
        cancelled.get("status").and_then(Json::as_str),
        Some("cancelled")
    );
}

#[test]
fn oauth_routes_save_the_app_start_report_and_cancel_a_sign_in() {
    let harness = Harness::new("studio-oauth-routes");
    let (_, apps) = get_json(harness.port, "/v1/studio/oauth/apps");
    assert_eq!(
        apps.get("apps").and_then(Json::as_array).map(<[Json]>::len),
        Some(3)
    );
    let (status, problem) = post_json(
        harness.port,
        "/v1/studio/oauth/youtube/start",
        &Json::object(vec![]),
    );
    assert_eq!(status, 409, "{problem}");
    let app = Json::object(vec![
        ("client_id", Json::string("client-id-123456")),
        ("client_secret", Json::string("client-secret-value")),
    ]);
    let (status, saved) = request(harness.port, "PUT", "/v1/studio/oauth/apps/youtube", &app);
    assert_eq!(status, 200, "{saved}");
    assert!(!saved.to_string().contains("client-secret-value"));
    let attempt = start_youtube_sign_in(&harness);
    assert_pending_then_cancel(&harness, &attempt);
    let (status, _) = get_json(harness.port, "/v1/studio/oauth/attempts/nope");
    assert_eq!(status, 404);
    let (status, removed) = delete_json(harness.port, "/v1/studio/oauth/apps/youtube");
    assert_eq!(status, 200, "{removed}");
    let (status, _) = post_json(
        harness.port,
        "/v1/studio/accounts/ghost/disconnect",
        &Json::object(vec![]),
    );
    assert_eq!(status, 404);
}
