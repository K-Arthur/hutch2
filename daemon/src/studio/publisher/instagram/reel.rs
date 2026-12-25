//! Instagram Reel container: share-to-feed switch and cover frame or image.

use crate::json::Json;
use crate::provider::HttpTransport;

use super::super::{PublishError, PublishRequest, TokenBundle};
use super::{caption_of, post_container, public_media_url};

pub(super) fn create_reel_container(
    token: &TokenBundle,
    user_id: &str,
    request: &PublishRequest<'_>,
    transport: &dyn HttpTransport,
) -> Result<String, PublishError> {
    let media = request.media.ok_or_else(|| {
        PublishError::invalid("media_required", "Instagram Reel needs rendered media")
    })?;
    let raw_url = media.get("public_url").and_then(Json::as_str).unwrap_or("");
    let mut fields = vec![
        ("media_type", "REELS".to_string()),
        (
            "video_url",
            public_media_url(raw_url, "Instagram Reel video")?,
        ),
        ("caption", caption_of(request)),
        ("share_to_feed", share_to_feed(request.copy).to_string()),
    ];
    fields.extend(cover_fields(media)?);
    if crate::studio::provenance::is_synthetic_request(request) {
        fields.push(("is_ai_generated", "true".to_string()));
    }
    post_container(token, user_id, &fields, transport, "Instagram Reel")
}

/// Reels share to the feed unless the plan item switches it off.
fn share_to_feed(copy: &Json) -> bool {
    copy.get("share_to_feed")
        .and_then(Json::as_bool)
        .unwrap_or(true)
}

/// A staged cover image wins over a frame offset: Graph accepts either, and
/// the image is the more deliberate choice.
fn cover_fields(media: &Json) -> Result<Vec<(&'static str, String)>, PublishError> {
    if let Some(url) = media
        .get("cover_public_url")
        .and_then(Json::as_str)
        .filter(|url| !url.is_empty())
    {
        return Ok(vec![(
            "cover_url",
            public_media_url(url, "Instagram Reel cover image")?,
        )]);
    }
    Ok(media
        .get("cover_offset_ms")
        .and_then(Json::as_u64)
        .map(|offset| vec![("thumb_offset", offset.to_string())])
        .unwrap_or_default())
}
