//! Pre-flight report: one row per publish check, computed from the stored
//! item, the validation violations, the account and the staging setup.

use crate::json::{self, Json};
use crate::studio::preflight::{AccountHealth, Env, compute};
use crate::studio::util::set;

fn make(platform: &str, mode: &str, media: &str, copy: &str) -> Json {
    json::parse(&format!(
        r#"{{"platform":"{platform}","publish_mode":"{mode}","state":"review",
        "account_id":"acct_1","media":{media},"copy":{copy}}}"#
    ))
    .expect("item json")
}

fn short_media(extra: &str) -> String {
    format!(
        r#"{{"path":"renders/short.mp4","duration_us":34000000,"width":1080,"height":1920,
        "file_size_bytes":1000,"loudness_lufs":-14.1{extra}}}"#
    )
}

fn env(account: AccountHealth, staging: bool) -> Env {
    Env {
        account,
        staging_ready: staging,
    }
}

fn row<'a>(report: &'a Json, id: &str) -> &'a Json {
    report
        .get("checks")
        .and_then(Json::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Json::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("no {id} row in {report}"))
}

fn status<'a>(report: &'a Json, id: &str) -> &'a str {
    row(report, id)
        .get("status")
        .and_then(Json::as_str)
        .unwrap_or("")
}

fn detail<'a>(report: &'a Json, id: &str) -> &'a str {
    row(report, id)
        .get("detail")
        .and_then(Json::as_str)
        .unwrap_or("")
}

fn count(report: &Json, key: &str) -> u64 {
    report
        .get("summary")
        .and_then(|summary| summary.get(key))
        .and_then(Json::as_u64)
        .unwrap_or(99)
}

fn ids(report: &Json) -> Vec<String> {
    report
        .get("checks")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(Json::as_str).map(str::to_string))
        .collect()
}

const YT_COPY: &str =
    r#"{"title":"Product launch: behind the build","description":"Watch the story."}"#;
const CAPTION: &str = r##"{"description":"Three small fixes. #studio"}"##;

#[test]
fn healthy_youtube_short_passes_with_a_thumbnail_warning_and_is_not_blocked() {
    let item = make("youtube_short", "direct", &short_media(""), YT_COPY);
    let report = compute(&item, &[], &env(AccountHealth::Connected, false));
    assert_eq!(
        ids(&report),
        [
            "duration",
            "aspect",
            "loudness",
            "characters",
            "thumbnail",
            "account"
        ]
    );
    assert_eq!(status(&report, "duration"), "pass");
    assert_eq!(detail(&report, "duration"), "0:34 · max 3:00");
    assert_eq!(detail(&report, "aspect"), "9:16 · 1080×1920");
    assert_eq!(status(&report, "loudness"), "pass");
    assert_eq!(detail(&report, "characters"), "32 / 100");
    assert_eq!(status(&report, "thumbnail"), "warn");
    assert_eq!(detail(&report, "thumbnail"), "Not set");
    assert_eq!(status(&report, "account"), "pass");
    assert_eq!(count(&report, "pass"), 5);
    assert_eq!(count(&report, "warn"), 1);
    assert_eq!(count(&report, "fail"), 0);
    assert_eq!(report.get("blocked").and_then(Json::as_bool), Some(false));
}

#[test]
fn wrong_aspect_and_duration_violations_fail_their_rows_and_block() {
    let media = r#"{"path":"renders/long.mp4","duration_us":240000000,"width":1920,"height":1080}"#;
    let item = make("youtube_short", "direct", media, YT_COPY);
    let violations = crate::studio::platform::validate_item(&item);
    let report = compute(&item, &violations, &env(AccountHealth::Connected, false));
    assert_eq!(status(&report, "duration"), "fail");
    assert_eq!(status(&report, "aspect"), "fail");
    assert_eq!(detail(&report, "aspect"), "16:9 · 1920×1080 · expects 9:16");
    assert_eq!(report.get("blocked").and_then(Json::as_bool), Some(true));
}

#[test]
fn loudness_is_pass_inside_two_lu_warn_outside_and_warn_when_unmeasured() {
    let run = |media: String| {
        let item = make("tiktok_video", "inbox", &media, CAPTION);
        compute(&item, &[], &env(AccountHealth::Connected, false))
    };
    let quiet = run(short_media("").replace("-14.1", "-20.4"));
    assert_eq!(status(&quiet, "loudness"), "warn");
    assert_eq!(detail(&quiet, "loudness"), "−20.4 LUFS · target −14");
    let unmeasured = run(short_media("").replace(r#","loudness_lufs":-14.1"#, ""));
    assert_eq!(status(&unmeasured, "loudness"), "warn");
    assert_eq!(detail(&unmeasured, "loudness"), "Not measured");
    assert_eq!(status(&run(short_media("")), "loudness"), "pass");
}

#[test]
fn instagram_direct_publish_is_blocked_until_staging_or_a_public_url_exists() {
    let item = make("instagram_reel", "direct", &short_media(""), CAPTION);
    let blocked = compute(&item, &[], &env(AccountHealth::Connected, false));
    assert_eq!(status(&blocked, "staging"), "fail");
    assert_eq!(detail(&blocked, "staging"), "Not configured");
    assert_eq!(blocked.get("blocked").and_then(Json::as_bool), Some(true));
    let staged = compute(&item, &[], &env(AccountHealth::Connected, true));
    assert_eq!(status(&staged, "staging"), "pass");
    assert_eq!(detail(&staged, "staging"), "Staged on publish");
    let url = short_media(r#","public_url":"https://cdn.example/a.mp4""#);
    let hosted = compute(
        &make("instagram_reel", "direct", &url, CAPTION),
        &[],
        &env(AccountHealth::Connected, false),
    );
    assert_eq!(status(&hosted, "staging"), "pass");
    assert_eq!(detail(&hosted, "staging"), "Public URL ready");
}

#[test]
fn instagram_export_mode_only_warns_about_missing_staging() {
    let item = make("instagram_reel", "export", &short_media(""), CAPTION);
    let report = compute(&item, &[], &env(AccountHealth::NotNeeded, false));
    assert_eq!(status(&report, "staging"), "warn");
    assert_eq!(report.get("blocked").and_then(Json::as_bool), Some(false));
    assert_eq!(status(&report, "account"), "pass");
    assert_eq!(detail(&report, "account"), "Not needed for export");
}

#[test]
fn tiktok_direct_posts_show_the_creator_info_runtime_check_but_inbox_posts_do_not() {
    let media = short_media(r#","video_codec":"h264""#);
    let direct = compute(
        &make("tiktok_video", "direct", &media, CAPTION),
        &[],
        &env(AccountHealth::Connected, false),
    );
    assert_eq!(status(&direct, "creator_info"), "warn");
    assert_eq!(detail(&direct, "creator_info"), "Checked at post time");
    assert_eq!(detail(&direct, "codec"), "H264 · MP4");
    let inbox = compute(
        &make("tiktok_video", "inbox", &media, CAPTION),
        &[],
        &env(AccountHealth::Connected, false),
    );
    assert!(!ids(&inbox).contains(&"creator_info".to_string()));
}

#[test]
fn account_health_drives_the_account_row() {
    let base = make("youtube_short", "direct", &short_media(""), YT_COPY);
    let check = |health| status(&compute(&base, &[], &env(health, false)), "account").to_string();
    assert_eq!(check(AccountHealth::Connected), "pass");
    assert_eq!(check(AccountHealth::Expiring), "warn");
    assert_eq!(check(AccountHealth::ReauthRequired), "fail");
    assert_eq!(check(AccountHealth::Missing), "fail");
}

#[test]
fn over_limit_copy_fails_the_characters_row_with_the_count() {
    let long = "x".repeat(103);
    let copy = format!(r#"{{"title":"{long}","description":"d"}}"#);
    let item = make("youtube_short", "direct", &short_media(""), &copy);
    let violations = crate::studio::platform::validate_item(&item);
    let report = compute(&item, &violations, &env(AccountHealth::Connected, false));
    assert_eq!(status(&report, "characters"), "fail");
    assert_eq!(detail(&report, "characters"), "103 / 100");
}

#[test]
fn unmapped_violations_surface_as_a_platform_settings_row() {
    let mut value = make("youtube_short", "direct", &short_media(""), YT_COPY);
    set(&mut value, "media", Json::Null);
    let violations = vec![crate::studio::platform::Violation {
        code: "file_too_large".to_string(),
        field: "media.file_size_bytes".to_string(),
        message: "file is too big".to_string(),
    }];
    let report = compute(&value, &violations, &env(AccountHealth::Connected, false));
    assert_eq!(status(&report, "settings"), "fail");
    assert_eq!(detail(&report, "settings"), "file is too big");
}

#[test]
fn stored_loudness_must_be_a_sane_negative_number() {
    let build = |lufs: &str| {
        let body = json::parse(&format!(
            r#"{{"platform":"youtube_short","copy":{{"title":"t"}},"media":{{"path":"a.mp4","loudness_lufs":{lufs}}}}}"#
        ))
        .expect("body");
        crate::studio::model::normalize_item(&body, "2026-12-24T00:00:00Z")
    };
    assert!(build("-14.1").is_ok());
    assert!(build("0").is_ok());
    assert_eq!(build("5").expect_err("positive").1, "invalid_field");
    assert_eq!(build("-90").expect_err("too quiet").1, "invalid_field");
    assert_eq!(build("\"loud\"").expect_err("text").1, "invalid_field");
}
