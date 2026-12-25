//! Per-platform setting checks: YouTube thumbnail, tags and category,
//! Instagram cover frame, TikTok container, codec and privacy level.

use crate::json::Json;

use super::super::{AdapterKind, Platform, PlatformSpec};
use super::Violation;

/// YouTube rejects custom thumbnails above 2 MiB.
pub const THUMBNAIL_MAX_BYTES: u64 = 2 * 1024 * 1024;
const YOUTUBE_TAG_BUDGET: usize = 500;
const TIKTOK_CONTAINERS: [&str; 3] = ["mp4", "mov", "webm"];
const TIKTOK_CODECS: [&str; 10] = [
    "h264", "avc", "avc1", "h265", "hevc", "hev1", "hvc1", "vp8", "vp9", "av1",
];
const TIKTOK_PRIVACY: [&str; 4] = [
    "PUBLIC_TO_EVERYONE",
    "MUTUAL_FOLLOW_FRIENDS",
    "FOLLOWER_OF_CREATOR",
    "SELF_ONLY",
];

pub(super) fn validate_settings(
    platform: Platform,
    spec: &PlatformSpec,
    copy: Option<&Json>,
    media: Option<&Json>,
    out: &mut Vec<Violation>,
) {
    match spec.adapter {
        AdapterKind::YouTube => {
            youtube_copy(copy, out);
            youtube_thumbnail(media, out);
            validate_synthetic_disclosure(spec.name, copy, media, out);
        }
        AdapterKind::Instagram => {
            instagram_cover(platform, media, out);
            validate_synthetic_disclosure(spec.name, copy, media, out);
        }
        AdapterKind::TikTok => {
            tiktok_privacy(copy, out);
            if platform == Platform::TikTokVideo {
                tiktok_video(media, out);
            }
            validate_synthetic_disclosure(spec.name, copy, media, out);
        }
        AdapterKind::Text => {}
    }
}

fn validate_synthetic_disclosure(
    platform_name: &str,
    copy: Option<&Json>,
    media: Option<&Json>,
    out: &mut Vec<Violation>,
) {
    let synthetic = media
        .and_then(|m| m.get("altered_or_synthetic_content"))
        .and_then(Json::as_bool)
        == Some(true);
    if !synthetic {
        return;
    }
    let disclosed = copy
        .and_then(|c| c.get("altered_or_synthetic_content"))
        .and_then(Json::as_bool)
        == Some(true);
    if !disclosed {
        out.push(Violation::new(
            "synthetic_disclosure_required",
            "copy.altered_or_synthetic_content",
            format!(
                "{platform_name} requires altered_or_synthetic_content = true when synthetic media is present"
            ),
        ));
    }
}

/// Lower-case extension of a relative path, or an empty string.
pub fn extension(path: &str) -> String {
    path.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn thumbnail_format_ok(path: &str) -> bool {
    matches!(extension(path).as_str(), "jpg" | "jpeg" | "png")
}

fn youtube_copy(copy: Option<&Json>, out: &mut Vec<Violation>) {
    let Some(copy) = copy else {
        return;
    };
    if let Some(category) = copy.get("category_id").and_then(Json::as_str)
        && !category.is_empty()
        && (category.len() > 3 || !category.chars().all(|ch| ch.is_ascii_digit()))
    {
        out.push(Violation::new(
            "invalid_category",
            "copy.category_id",
            "category_id must be a numeric YouTube category id such as 22",
        ));
    }
    let Some(tags) = copy.get("tags").and_then(Json::as_array) else {
        return;
    };
    let budget: usize = tags
        .iter()
        .filter_map(Json::as_str)
        .map(|tag| tag.chars().count() + if tag.contains(' ') { 2 } else { 0 })
        .sum::<usize>()
        + tags.len().saturating_sub(1);
    if budget > YOUTUBE_TAG_BUDGET {
        out.push(Violation::new(
            "tags_too_long",
            "copy.tags",
            format!("YouTube tags use {budget} of {YOUTUBE_TAG_BUDGET} characters"),
        ));
    }
}

fn youtube_thumbnail(media: Option<&Json>, out: &mut Vec<Violation>) {
    let Some(media) = media else {
        return;
    };
    let cover = media.get("cover_path").and_then(Json::as_str).unwrap_or("");
    if cover.is_empty() {
        return;
    }
    if !thumbnail_format_ok(cover) {
        out.push(Violation::new(
            "thumbnail_format_invalid",
            "media.cover_path",
            "YouTube thumbnails must be JPG or PNG",
        ));
    }
    if let Some(size) = media.get("cover_size_bytes").and_then(Json::as_u64)
        && size > THUMBNAIL_MAX_BYTES
    {
        out.push(Violation::new(
            "thumbnail_too_large",
            "media.cover_size_bytes",
            format!("thumbnail is {size} bytes; YouTube allows {THUMBNAIL_MAX_BYTES}"),
        ));
    }
}

fn instagram_cover(platform: Platform, media: Option<&Json>, out: &mut Vec<Violation>) {
    if platform != Platform::InstagramReel {
        return;
    }
    let Some(media) = media else {
        return;
    };
    let offset = media.get("cover_offset_ms").and_then(Json::as_u64);
    let duration_ms = media
        .get("duration_us")
        .and_then(Json::as_u64)
        .map(|us| us / 1000);
    if let (Some(offset), Some(duration_ms)) = (offset, duration_ms)
        && offset > duration_ms
    {
        out.push(Violation::new(
            "cover_offset_out_of_range",
            "media.cover_offset_ms",
            format!("cover frame at {offset} ms is past the {duration_ms} ms video"),
        ));
    }
}

fn tiktok_video(media: Option<&Json>, out: &mut Vec<Violation>) {
    let Some(media) = media else {
        return;
    };
    let path = media.get("path").and_then(Json::as_str).unwrap_or("");
    if !path.is_empty() && !TIKTOK_CONTAINERS.contains(&extension(path).as_str()) {
        out.push(Violation::new(
            "video_container_unsupported",
            "media.path",
            "TikTok accepts MP4, MOV or WebM video files",
        ));
    }
    if let Some(codec) = media.get("video_codec").and_then(Json::as_str) {
        let normal: String = codec
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if !TIKTOK_CODECS.contains(&normal.as_str()) {
            out.push(Violation::new(
                "video_codec_unsupported",
                "media.video_codec",
                format!("TikTok accepts H.264, H.265, VP8, VP9 or AV1; got {codec}"),
            ));
        }
    }
}

fn tiktok_privacy(copy: Option<&Json>, out: &mut Vec<Violation>) {
    let Some(copy) = copy else {
        return;
    };
    let level = copy
        .get("privacy_level")
        .and_then(Json::as_str)
        .or_else(|| {
            copy.get("tiktok")
                .and_then(|t| t.get("privacy_level"))
                .and_then(Json::as_str)
        });
    if let Some(level) = level
        && !level.is_empty()
        && !TIKTOK_PRIVACY.contains(&level)
    {
        out.push(Violation::new(
            "invalid_privacy_level",
            "copy.privacy_level",
            "privacy_level must be one of the values from TikTok Creator Info",
        ));
    }
}
