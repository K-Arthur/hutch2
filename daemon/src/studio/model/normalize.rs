//! Item create/edit normalization: copy, media, schedule, approval defaults.

use crate::json::Json;
use crate::studio::platform::Platform;
use crate::studio::util::{
    RouteError, as_object, bad_request, next_id, optional_bool, optional_string, optional_u64,
    parse_utc, reject_unknown, safe_relative_path, string_field, valid_id, valid_sha256_hex,
};

use super::PUBLISH_MODES;

pub fn normalize_item(body: &Json, now: &str) -> Result<Json, RouteError> {
    reject_unknown(
        body,
        &[
            "state",
            "source_asset_id",
            "variant_of",
            "platform",
            "account_id",
            "publish_mode",
            "media",
            "copy",
            "scheduled_for",
            "timezone",
        ],
        "item create",
    )?;
    let platform = item_platform(body)?;
    let publish_mode = item_publish_mode(body, platform)?;
    let state = item_state(body)?;
    let copy = normalize_copy(body.get("copy"))?;
    let media = normalize_media(body.get("media"))?;
    let (scheduled_for, timezone) = normalize_schedule(body, "UTC")?;
    let item_id = next_id("item");
    Ok(Json::object(vec![
        ("item_id", Json::string(&item_id)),
        ("state", Json::string(state)),
        ("platform", Json::string(platform.as_str())),
        ("account_id", optional_id(body, "account_id")?),
        ("source_asset_id", optional_id(body, "source_asset_id")?),
        ("variant_of", optional_id(body, "variant_of")?),
        ("publish_mode", Json::string(publish_mode)),
        ("media", media),
        ("copy", copy),
        ("scheduled_for", scheduled_for),
        ("timezone", Json::string(timezone)),
        ("content_hash", Json::Null),
        ("approval", approval_pending()),
        ("provider", provider_default()),
        ("created_at", Json::string(now)),
        ("updated_at", Json::string(now)),
    ]))
}

fn item_platform(body: &Json) -> Result<Platform, RouteError> {
    let name = string_field(body, "platform", "item")?;
    Platform::parse(&name)
        .ok_or_else(|| bad_request("invalid_platform", format!("unsupported platform {name}")))
}

fn item_publish_mode(body: &Json, platform: Platform) -> Result<String, RouteError> {
    let mode =
        optional_string(body, "publish_mode", "item")?.unwrap_or_else(|| "dry_run".to_string());
    if !PUBLISH_MODES.contains(&mode.as_str()) {
        return Err(bad_request(
            "invalid_publish_mode",
            "publish_mode is not supported",
        ));
    }
    if mode == "inbox" && platform != Platform::TikTokVideo {
        return Err(bad_request(
            "invalid_publish_mode",
            "inbox publish mode is only for tiktok_video",
        ));
    }
    Ok(mode)
}

fn item_state(body: &Json) -> Result<String, RouteError> {
    let state = optional_string(body, "state", "item")?.unwrap_or_else(|| "draft".to_string());
    if !matches!(state.as_str(), "idea" | "draft") {
        return Err(bad_request(
            "invalid_state",
            "a new item must start as idea or draft",
        ));
    }
    Ok(state)
}

fn optional_id(body: &Json, key: &str) -> Result<Json, RouteError> {
    match optional_string(body, key, "item")? {
        Some(id) if valid_id(&id) => Ok(Json::string(id)),
        Some(_) => Err(bad_request("invalid_field", format!("{key} is malformed"))),
        None => Ok(Json::Null),
    }
}

pub(super) fn normalize_copy(value: Option<&Json>) -> Result<Json, RouteError> {
    let Some(copy) = value else {
        return Ok(Json::object(vec![]));
    };
    as_object(copy, "copy")?;
    reject_unknown(
        copy,
        &[
            "title",
            "description",
            "text",
            "thread",
            "hashtags",
            "chapters",
            "privacy",
            "captions",
            "privacy_level",
            "tiktok",
            "tags",
            "category_id",
            "share_to_feed",
            "altered_or_synthetic_content",
        ],
        "copy",
    )?;
    for key in [
        "title",
        "description",
        "text",
        "captions",
        "privacy",
        "privacy_level",
        "category_id",
    ] {
        optional_string(copy, key, "copy")?;
    }
    let _ = optional_bool(copy, "share_to_feed", "copy")?;
    let _ = optional_bool(copy, "altered_or_synthetic_content", "copy")?;
    for key in ["thread", "hashtags", "chapters", "tags"] {
        if let Some(value) = copy.get(key) {
            super::plan::string_array(Some(value), &format!("copy.{key}"))?;
        }
    }
    if let Some(tiktok) = copy.get("tiktok")
        && tiktok.as_object().is_none()
    {
        return Err(bad_request(
            "invalid_field",
            "copy.tiktok must be an object",
        ));
    }
    if let Some(tiktok) = copy.get("tiktok") {
        for key in ["allow_comments", "allow_duet", "allow_stitch"] {
            let _ = optional_bool(tiktok, key, "copy.tiktok")?;
        }
    }
    Ok(copy.clone())
}

pub(super) fn normalize_media(value: Option<&Json>) -> Result<Json, RouteError> {
    let Some(media) = value else {
        return Ok(Json::Null);
    };
    if matches!(media, Json::Null) {
        return Ok(Json::Null);
    }
    as_object(media, "media")?;
    reject_unknown(
        media,
        &[
            "output_id",
            "path",
            "sha256",
            "cover_path",
            "public_url",
            "duration_us",
            "width",
            "height",
            "aspect_ratio",
            "file_size_bytes",
            "has_audio",
            "slides",
            "cover_offset_ms",
            "cover_size_bytes",
            "cover_public_url",
            "video_codec",
            "audio_codec",
            "loudness_lufs",
            "qc_id",
            "source_project_id",
            "altered_or_synthetic_content",
            "synthetic_provenance",
        ],
        "media",
    )?;
    validate_media_strings(media)?;
    for key in [
        "duration_us",
        "width",
        "height",
        "file_size_bytes",
        "cover_offset_ms",
        "cover_size_bytes",
    ] {
        optional_u64(media, key, "media")?;
    }
    let _ = optional_bool(media, "has_audio", "media")?;
    let _ = optional_bool(media, "altered_or_synthetic_content", "media")?;
    validate_loudness(media)?;
    validate_slides_field(media.get("slides"))?;
    Ok(media.clone())
}

fn validate_media_strings(media: &Json) -> Result<(), RouteError> {
    for key in [
        "output_id",
        "path",
        "sha256",
        "cover_path",
        "public_url",
        "aspect_ratio",
        "cover_public_url",
        "video_codec",
        "audio_codec",
        "qc_id",
        "source_project_id",
    ] {
        if let Some(text) = optional_string(media, key, "media")? {
            if matches!(key, "qc_id" | "source_project_id") && !text.is_empty() && !valid_id(&text)
            {
                return Err(bad_request(
                    "invalid_field",
                    format!("media.{key} is malformed"),
                ));
            }
            if matches!(key, "path" | "cover_path")
                && !text.is_empty()
                && !safe_relative_path(&text)
            {
                return Err(bad_request(
                    "invalid_field",
                    format!("media.{key} is not a safe relative path"),
                ));
            }
            if key == "sha256" && !text.is_empty() && !valid_sha256_hex(&text) {
                return Err(bad_request("invalid_field", "media.sha256 is malformed"));
            }
            if matches!(key, "public_url" | "cover_public_url")
                && !text.is_empty()
                && !text.starts_with("https://")
            {
                return Err(bad_request(
                    "invalid_field",
                    format!("media.{key} must be https"),
                ));
            }
        }
    }
    Ok(())
}

fn validate_slides_field(value: Option<&Json>) -> Result<(), RouteError> {
    let Some(value) = value else {
        return Ok(());
    };
    let slides = value
        .as_array()
        .ok_or_else(|| bad_request("invalid_field", "media.slides must be an array"))?;
    for slide in slides {
        match slide {
            Json::String(path) => {
                if !safe_relative_path(path) {
                    return Err(bad_request("invalid_field", "slide path is not safe"));
                }
            }
            Json::Object(_) => {
                reject_unknown(slide, &["path", "public_url", "format"], "slide")?;
                if let Some(path) = optional_string(slide, "path", "slide")?
                    && !path.is_empty()
                    && !safe_relative_path(&path)
                {
                    return Err(bad_request("invalid_field", "slide.path is not safe"));
                }
                if let Some(url) = optional_string(slide, "public_url", "slide")?
                    && !url.is_empty()
                    && !url.starts_with("https://")
                {
                    return Err(bad_request(
                        "invalid_field",
                        "slide.public_url must be https",
                    ));
                }
            }
            _ => {
                return Err(bad_request(
                    "invalid_field",
                    "media.slides entries must be strings or objects",
                ));
            }
        }
    }
    Ok(())
}

pub fn normalize_schedule(body: &Json, default_tz: &str) -> Result<(Json, String), RouteError> {
    let scheduled = match optional_string(body, "scheduled_for", "item")? {
        Some(slot) => {
            parse_utc(&slot).map_err(|_| {
                bad_request(
                    "invalid_schedule",
                    "scheduled_for must be RFC3339 UTC with Z",
                )
            })?;
            Json::string(slot)
        }
        None => Json::Null,
    };
    let timezone =
        optional_string(body, "timezone", "item")?.unwrap_or_else(|| default_tz.to_string());
    if !valid_timezone(&timezone) {
        return Err(bad_request(
            "invalid_schedule",
            "timezone name is malformed",
        ));
    }
    Ok((scheduled, timezone))
}

pub fn valid_timezone(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '-' | '+'))
}

pub fn approval_pending() -> Json {
    Json::object(vec![
        ("state", Json::string("pending")),
        ("approval_id", Json::Null),
        ("bound_hash", Json::Null),
        ("decided_by", Json::Null),
        ("decided_at", Json::Null),
    ])
}

pub fn provider_default() -> Json {
    Json::object(vec![
        ("publish_id", Json::Null),
        ("post_url", Json::Null),
        ("idempotency_key", Json::Null),
        ("attempts", Json::from(0)),
        ("last_error", Json::Null),
        ("next_attempt_at", Json::Null),
        ("last_attempt_at", Json::Null),
        ("needs_confirmation", Json::from(false)),
        ("missed_at", Json::Null),
    ])
}

/// Integrated loudness in LUFS as measured by the render check; only a sane
/// negative number is stored so pre-flight never reasons about garbage.
fn validate_loudness(media: &Json) -> Result<(), RouteError> {
    let Some(value) = media
        .get("loudness_lufs")
        .filter(|v| !matches!(v, Json::Null))
    else {
        return Ok(());
    };
    match value.as_f64() {
        Some(lufs) if (-70.0..=0.0).contains(&lufs) => Ok(()),
        _ => Err(bad_request(
            "invalid_field",
            "media.loudness_lufs must be a number between -70 and 0",
        )),
    }
}
