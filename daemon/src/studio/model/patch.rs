//! Item edit patches: validate new fields and invalidate approval on change.

use crate::json::Json;
use crate::studio::platform::Platform;
use crate::studio::util::{RouteError, bad_request, parse_utc, reject_unknown, valid_id};

use super::PUBLISH_MODES;
use super::normalize::{normalize_copy, normalize_media, valid_timezone};

/// Apply an edit patch to an existing item. Any content edit invalidates the
/// approval, clears the content hash and reverts a validated item to draft.
pub fn apply_patch(item: &mut Json, patch: &Json, now: &str) -> Result<(), RouteError> {
    reject_unknown(
        patch,
        &[
            "platform",
            "account_id",
            "source_asset_id",
            "variant_of",
            "publish_mode",
            "media",
            "copy",
            "scheduled_for",
            "timezone",
        ],
        "item patch",
    )?;
    let mut changed = apply_platform_patch(item, patch)?;
    changed = apply_ids_patch(item, patch)? || changed;
    let platform_name = item
        .get("platform")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    changed = apply_mode_patch(item, patch, &platform_name)? || changed;
    changed = apply_content_patch(item, patch)? || changed;
    changed = apply_schedule_patch(item, patch)? || changed;
    if changed {
        crate::studio::model::invalidate_approval(item);
        crate::studio::util::set(item, "updated_at", Json::string(now));
    }
    Ok(())
}

fn apply_platform_patch(item: &mut Json, patch: &Json) -> Result<bool, RouteError> {
    let Some(value) = patch.get("platform") else {
        return Ok(false);
    };
    let text = value
        .as_str()
        .ok_or_else(|| bad_request("invalid_field", "platform must be a string"))?;
    let canonical = Platform::parse(text)
        .ok_or_else(|| bad_request("invalid_platform", format!("unsupported platform {text}")))?
        .as_str();
    crate::studio::util::set(item, "platform", Json::string(canonical));
    Ok(true)
}

fn apply_ids_patch(item: &mut Json, patch: &Json) -> Result<bool, RouteError> {
    let mut changed = false;
    for key in ["account_id", "source_asset_id", "variant_of"] {
        let Some(value) = patch.get(key) else {
            continue;
        };
        let replacement = if matches!(value, Json::Null) {
            Json::Null
        } else {
            let id = value.as_str().ok_or_else(|| {
                bad_request("invalid_field", format!("{key} must be a string or null"))
            })?;
            if !valid_id(id) {
                return Err(bad_request("invalid_field", format!("{key} is malformed")));
            }
            Json::string(id)
        };
        crate::studio::util::set(item, key, replacement);
        changed = true;
    }
    Ok(changed)
}

fn apply_mode_patch(item: &mut Json, patch: &Json, platform: &str) -> Result<bool, RouteError> {
    let Some(value) = patch.get("publish_mode") else {
        return Ok(false);
    };
    let mode = value
        .as_str()
        .ok_or_else(|| bad_request("invalid_field", "publish_mode must be a string"))?;
    if !PUBLISH_MODES.contains(&mode) {
        return Err(bad_request(
            "invalid_publish_mode",
            "publish_mode is not supported",
        ));
    }
    if mode == "inbox" && platform != "tiktok_video" {
        return Err(bad_request(
            "invalid_publish_mode",
            "inbox publish mode is only for tiktok_video",
        ));
    }
    crate::studio::util::set(item, "publish_mode", Json::string(mode));
    Ok(true)
}

fn apply_content_patch(item: &mut Json, patch: &Json) -> Result<bool, RouteError> {
    let mut changed = false;
    if let Some(value) = patch.get("media") {
        let media = normalize_media(Some(value))?;
        crate::studio::util::set(item, "media", media);
        changed = true;
    }
    if let Some(value) = patch.get("copy") {
        if value.as_object().is_none() {
            return Err(bad_request("invalid_field", "copy must be an object"));
        }
        let copy = normalize_copy(Some(value))?;
        crate::studio::util::set(item, "copy", copy);
        changed = true;
    }
    Ok(changed)
}

fn apply_schedule_patch(item: &mut Json, patch: &Json) -> Result<bool, RouteError> {
    let mut changed = false;
    if let Some(value) = patch.get("scheduled_for") {
        let replacement = if matches!(value, Json::Null) {
            Json::Null
        } else {
            let slot = value
                .as_str()
                .ok_or_else(|| bad_request("invalid_schedule", "scheduled_for must be a string"))?;
            parse_utc(slot).map_err(|_| {
                bad_request(
                    "invalid_schedule",
                    "scheduled_for must be RFC3339 UTC with Z",
                )
            })?;
            Json::string(slot)
        };
        crate::studio::util::set(item, "scheduled_for", replacement);
        changed = true;
    }
    if let Some(value) = patch.get("timezone") {
        let zone = value
            .as_str()
            .ok_or_else(|| bad_request("invalid_schedule", "timezone must be a string"))?;
        if !valid_timezone(zone) {
            return Err(bad_request(
                "invalid_schedule",
                "timezone name is malformed",
            ));
        }
        crate::studio::util::set(item, "timezone", Json::string(zone));
        changed = true;
    }
    Ok(changed)
}
