//! TikTok Direct Post `post_info`: explicit privacy choice, interaction
//! toggles (all off unless the plan item allows them) and cover timestamp.

use crate::json::Json;
use crate::studio::publisher::{PublishError, PublishRequest};

const PRIVACY_LEVELS: [&str; 4] = [
    "PUBLIC_TO_EVERYONE",
    "MUTUAL_FOLLOW_FRIENDS",
    "FOLLOWER_OF_CREATOR",
    "SELF_ONLY",
];
const TITLE_MAX_CHARS: usize = 2200;
const DEFAULT_COVER_MS: u64 = 1000;

pub(super) fn direct_post_info(request: &PublishRequest<'_>) -> Result<Json, PublishError> {
    let copy = request.copy;
    let title = copy
        .get("title")
        .and_then(Json::as_str)
        .or_else(|| copy.get("description").and_then(Json::as_str))
        .unwrap_or("")
        .chars()
        .take(TITLE_MAX_CHARS)
        .collect::<String>();
    let mut fields = vec![
        ("title", Json::string(title)),
        ("privacy_level", Json::string(privacy_level(copy)?)),
        (
            "disable_comment",
            Json::from(!allowed(copy, "allow_comments")),
        ),
        ("disable_duet", Json::from(!allowed(copy, "allow_duet"))),
        ("disable_stitch", Json::from(!allowed(copy, "allow_stitch"))),
        (
            "video_cover_timestamp_ms",
            Json::from(cover_timestamp(request.media)),
        ),
    ];
    if crate::studio::provenance::is_synthetic_request(request) {
        fields.push(("is_aigc", Json::from(true)));
    }
    Ok(Json::object(fields))
}

fn privacy_level(copy: &Json) -> Result<&str, PublishError> {
    copy.get("privacy_level")
        .and_then(Json::as_str)
        .or_else(|| {
            copy.get("tiktok")
                .and_then(|tiktok| tiktok.get("privacy_level"))
                .and_then(Json::as_str)
        })
        .filter(|value| PRIVACY_LEVELS.contains(value))
        .ok_or_else(|| {
            PublishError::invalid(
                "privacy_choice_required",
                "TikTok direct post needs an explicit privacy_level choice",
            )
        })
}

/// An interaction stays disabled unless the item explicitly allows it.
fn allowed(copy: &Json, key: &str) -> bool {
    copy.get("tiktok")
        .and_then(|tiktok| tiktok.get(key))
        .and_then(Json::as_bool)
        .unwrap_or(false)
}

fn cover_timestamp(media: Option<&Json>) -> u64 {
    media
        .and_then(|media| media.get("cover_offset_ms"))
        .and_then(Json::as_u64)
        .unwrap_or(DEFAULT_COVER_MS)
}
