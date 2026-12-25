//! One function per pre-flight row, split out of the report builder.

use crate::json::Json;

use super::super::platform::{AdapterKind, Aspect, Platform, PlatformSpec, Violation, extension};
use super::{AccountHealth, Env, Group, Row, Status, first_in};

pub(super) fn media_rows(
    media: Option<&Json>,
    spec: &PlatformSpec,
    violations: &[Violation],
    rows: &mut Vec<Row>,
) {
    if !spec.video_required {
        return;
    }
    rows.push(duration_row(media, spec, violations));
    if spec.aspect.is_some() {
        rows.push(aspect_row(media, spec, violations));
    }
    rows.push(loudness_row(media));
}

fn minutes(us: u64) -> String {
    let seconds = us / 1_000_000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn duration_row(media: Option<&Json>, spec: &PlatformSpec, violations: &[Violation]) -> Row {
    let micros = media
        .and_then(|item| item.get("duration_us"))
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let Some(failure) = first_in(violations, Group::Duration) else {
        let detail = format!(
            "{} · max {}",
            minutes(micros),
            minutes(spec.max_duration_us)
        );
        return Row::new("duration", "Duration", Status::Pass, detail);
    };
    let detail = if media.is_none() {
        "No media attached".to_string()
    } else if failure.code == "duration_out_of_range" {
        format!(
            "{} · outside {}–{}",
            minutes(micros),
            minutes(spec.min_duration_us),
            minutes(spec.max_duration_us)
        )
    } else {
        failure.message.clone()
    };
    Row::new("duration", "Duration", Status::Fail, detail)
}

fn ratio_label(width: u64, height: u64) -> String {
    let ratio = width as f64 / height as f64;
    let near = |target: f64| (ratio - target).abs() <= target * 0.03;
    if near(9.0 / 16.0) {
        "9:16".to_string()
    } else if near(16.0 / 9.0) {
        "16:9".to_string()
    } else if near(1.0) {
        "1:1".to_string()
    } else if near(0.8) {
        "4:5".to_string()
    } else {
        format!("{ratio:.2}:1")
    }
}

fn aspect_row(media: Option<&Json>, spec: &PlatformSpec, violations: &[Violation]) -> Row {
    let read = |key: &str| {
        media
            .and_then(|item| item.get(key))
            .and_then(Json::as_u64)
            .unwrap_or(0)
    };
    let (width, height) = (read("width"), read("height"));
    if width == 0 || height == 0 {
        let status = if first_in(violations, Group::Aspect).is_some() {
            Status::Fail
        } else {
            Status::Warn
        };
        return Row::new("aspect", "Aspect ratio", status, "Dimensions not recorded");
    }
    let label = ratio_label(width, height);
    if first_in(violations, Group::Aspect).is_none() {
        return Row::new(
            "aspect",
            "Aspect ratio",
            Status::Pass,
            format!("{label} · {width}×{height}"),
        );
    }
    let expected = match spec.aspect {
        Some(Aspect::Landscape16x9) => "16:9",
        _ => "9:16",
    };
    let detail = format!("{label} · {width}×{height} · expects {expected}");
    Row::new("aspect", "Aspect ratio", Status::Fail, detail)
}

const TARGET_LUFS: f64 = -14.0;
const LUFS_TOLERANCE: f64 = 2.0;

fn lufs_text(value: f64) -> String {
    format!("−{:.1}", value.abs())
}

fn loudness_row(media: Option<&Json>) -> Row {
    let measured = media
        .and_then(|item| item.get("loudness_lufs"))
        .and_then(Json::as_f64);
    let Some(value) = measured else {
        return Row::new("loudness", "Loudness", Status::Warn, "Not measured");
    };
    if (value - TARGET_LUFS).abs() <= LUFS_TOLERANCE {
        return Row::new(
            "loudness",
            "Loudness",
            Status::Pass,
            format!("{} LUFS", lufs_text(value)),
        );
    }
    let detail = format!("{} LUFS · target −{}", lufs_text(value), TARGET_LUFS.abs());
    Row::new("loudness", "Loudness", Status::Warn, detail)
}

pub(super) fn characters_row(
    copy: Option<&Json>,
    spec: &PlatformSpec,
    violations: &[Violation],
) -> Row {
    let text = |key: &str| {
        copy.and_then(|item| item.get(key))
            .and_then(Json::as_str)
            .unwrap_or("")
    };
    let (field, used, limit) = if let Some(limit) = spec.title_max {
        ("copy.title", text("title").chars().count(), limit)
    } else {
        let body = if text("description").is_empty() {
            text("text")
        } else {
            text("description")
        };
        let limit = spec.text_max.unwrap_or(0);
        ("copy.description", body.chars().count(), limit)
    };
    let counted = format!("{used} / {limit}");
    match first_in(violations, Group::Characters) {
        None => Row::new("characters", "Characters", Status::Pass, counted),
        Some(failure) if failure.field == field || failure.field == "copy.text" => {
            Row::new("characters", "Characters", Status::Fail, counted)
        }
        Some(failure) => Row::new("characters", "Characters", Status::Fail, &failure.message),
    }
}

pub(super) fn platform_rows(
    platform: Platform,
    spec: &PlatformSpec,
    media: Option<&Json>,
    mode: &str,
    violations: &[Violation],
    env: &Env,
    rows: &mut Vec<Row>,
) {
    match spec.adapter {
        AdapterKind::YouTube => rows.push(thumbnail_row(media, violations)),
        AdapterKind::Instagram => rows.push(staging_row(media, mode, env)),
        AdapterKind::TikTok if platform == Platform::TikTokVideo => {
            rows.push(codec_row(media, violations));
        }
        _ => {}
    }
}

fn thumbnail_row(media: Option<&Json>, violations: &[Violation]) -> Row {
    if let Some(failure) = first_in(violations, Group::Thumbnail) {
        return Row::new("thumbnail", "Thumbnail", Status::Fail, &failure.message);
    }
    let cover = media
        .and_then(|item| item.get("cover_path"))
        .and_then(Json::as_str)
        .unwrap_or("");
    if cover.is_empty() {
        Row::new("thumbnail", "Thumbnail", Status::Warn, "Not set")
    } else {
        Row::new("thumbnail", "Thumbnail", Status::Pass, "Custom thumbnail")
    }
}

fn has_public_url(media: Option<&Json>) -> bool {
    let https = |value: Option<&str>| value.is_some_and(|url| url.starts_with("https://"));
    let Some(media) = media else {
        return false;
    };
    if https(media.get("public_url").and_then(Json::as_str)) {
        return true;
    }
    let slides = media.get("slides").and_then(Json::as_array).unwrap_or(&[]);
    !slides.is_empty()
        && slides
            .iter()
            .all(|slide| https(slide.get("public_url").and_then(Json::as_str)))
}

fn staging_row(media: Option<&Json>, mode: &str, env: &Env) -> Row {
    if has_public_url(media) {
        return Row::new("staging", "Media staging", Status::Pass, "Public URL ready");
    }
    if env.staging_ready {
        return Row::new(
            "staging",
            "Media staging",
            Status::Pass,
            "Staged on publish",
        );
    }
    let status = if mode == "direct" {
        Status::Fail
    } else {
        Status::Warn
    };
    Row::new("staging", "Media staging", status, "Not configured")
}

fn codec_row(media: Option<&Json>, violations: &[Violation]) -> Row {
    if let Some(failure) = first_in(violations, Group::Codec) {
        return Row::new("codec", "Codec", Status::Fail, &failure.message);
    }
    let read = |key: &str| {
        media
            .and_then(|item| item.get(key))
            .and_then(Json::as_str)
            .unwrap_or("")
    };
    let codec = read("video_codec").to_ascii_uppercase();
    let container = extension(read("path")).to_ascii_uppercase();
    let detail = match (codec.is_empty(), container.is_empty()) {
        (false, false) => format!("{codec} · {container}"),
        (false, true) => codec,
        (true, _) => container,
    };
    Row::new("codec", "Codec", Status::Pass, detail)
}

pub(super) fn account_row(health: AccountHealth, mode: &str) -> Row {
    let (status, detail) = match health {
        AccountHealth::Connected => (Status::Pass, "Connected"),
        AccountHealth::Expiring => (Status::Warn, "Token expiring"),
        AccountHealth::Expired => (Status::Warn, "Token expired · refreshes on publish"),
        AccountHealth::ReauthRequired => (Status::Fail, "Reconnect required"),
        AccountHealth::Missing => (Status::Fail, "No account linked"),
        AccountHealth::NotNeeded if mode == "export" => (Status::Pass, "Not needed for export"),
        AccountHealth::NotNeeded => (Status::Pass, "Not needed for dry run"),
    };
    Row::new("account", "Account", status, detail)
}
