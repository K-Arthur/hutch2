//! YouTube extras: quota-aware error mapping, custom thumbnails (JPG/PNG,
//! at most 2 MiB, set after the video exists) and snippet category/tags.

use std::fs;

use crate::json::Json;
use crate::provider::HttpTransport;
use crate::studio::platform::{THUMBNAIL_MAX_BYTES, extension};
use crate::studio::util::resolve_workspace_path;

use super::super::http_util::{adapter_error, bearer_headers, request_with_headers};
use super::super::{PublishError, PublishErrorKind, PublishRequest};

const THUMBNAIL_URL: &str = "https://www.googleapis.com/upload/youtube/v3/thumbnails/set";
const DEFAULT_CATEGORY: &str = "22";
const DAY_SECONDS: u64 = 86_400;
/// Quota resets at midnight Pacific. Pacific standard midnight is 08:00 UTC;
/// in daylight time the reset is an hour earlier, so retrying at 08:00 UTC is
/// never too early.
const PACIFIC_MIDNIGHT_UTC_SECONDS: u64 = 8 * 3600;

pub(super) struct Thumbnail {
    bytes: Vec<u8>,
    content_type: &'static str,
}

/// Map a YouTube error reply. Quota exhaustion is a wait, not a credential
/// problem, so it must never mark the account as needing reconnection.
pub(super) fn youtube_error(status: u16, body: &str) -> PublishError {
    match error_reason(body).as_deref() {
        Some("quotaExceeded" | "dailyLimitExceeded") => quota_error(),
        Some("rateLimitExceeded" | "userRateLimitExceeded") => PublishError::new(
            PublishErrorKind::RateLimited,
            "rate_limited",
            "YouTube is rate limiting this account; Hutch will retry with backoff",
        ),
        Some("uploadLimitExceeded") => PublishError::new(
            PublishErrorKind::Permanent,
            "youtube_upload_limit_exceeded",
            "This YouTube channel hit its daily upload limit; try again tomorrow",
        ),
        _ => adapter_error("youtube", status, body),
    }
}

fn quota_error() -> PublishError {
    let mut error = PublishError::new(
        PublishErrorKind::RateLimited,
        "youtube_quota_exceeded",
        "YouTube Data API quota is exhausted for today; Hutch will retry after it resets at midnight Pacific time",
    );
    error.retry_after_seconds = seconds_until_quota_reset();
    error
}

fn error_reason(body: &str) -> Option<String> {
    let value = crate::json::parse(body).ok()?;
    let first = value.get("error")?.get("errors")?.as_array()?.first()?;
    first.get("reason")?.as_str().map(str::to_string)
}

fn seconds_until_quota_reset() -> Option<u64> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(quota_wait_from(now))
}

pub(super) fn quota_wait_from(now_epoch_seconds: u64) -> u64 {
    let since_reset =
        (now_epoch_seconds + DAY_SECONDS - PACIFIC_MIDNIGHT_UTC_SECONDS) % DAY_SECONDS;
    (DAY_SECONDS - since_reset).max(60)
}

pub(super) fn category_id(copy: &Json) -> String {
    copy.get("category_id")
        .and_then(Json::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_CATEGORY)
        .to_string()
}

/// Explicit `tags` win; hashtags are the fallback so older items keep working.
pub(super) fn tags(copy: &Json) -> Vec<Json> {
    let key = if copy.get("tags").and_then(Json::as_array).is_some() {
        "tags"
    } else {
        "hashtags"
    };
    copy.get(key)
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
        .map(|tag| Json::string(tag.trim_start_matches('#')))
        .collect()
}

/// Read and check the thumbnail before the video is uploaded, so a bad
/// image fails the publish without leaving an orphan video behind.
pub(super) fn load_thumbnail(
    request: &PublishRequest<'_>,
) -> Result<Option<Thumbnail>, PublishError> {
    let Some(cover) = request
        .media
        .and_then(|media| media.get("cover_path"))
        .and_then(Json::as_str)
        .filter(|path| !path.is_empty())
    else {
        return Ok(None);
    };
    let content_type = match extension(cover).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        _ => {
            return Err(PublishError::invalid(
                "thumbnail_format_invalid",
                "YouTube thumbnails must be JPG or PNG",
            ));
        }
    };
    let resolved = resolve_workspace_path(request.workspace, cover, "YouTube thumbnail")
        .map_err(|(_, code, message)| PublishError::invalid(&code, message))?;
    let bytes = fs::read(&resolved).map_err(|error| {
        PublishError::new(
            PublishErrorKind::Transient,
            "media_read_failed",
            format!("cannot read thumbnail for upload: {error}"),
        )
    })?;
    if bytes.len() as u64 > THUMBNAIL_MAX_BYTES {
        return Err(PublishError::invalid(
            "thumbnail_too_large",
            format!(
                "thumbnail is {} bytes; YouTube allows {THUMBNAIL_MAX_BYTES}",
                bytes.len()
            ),
        ));
    }
    Ok(Some(Thumbnail {
        bytes,
        content_type,
    }))
}

/// Set the thumbnail on an already-published video. A failure here is
/// reported in the receipt but never fails or repeats the video upload.
pub(super) fn set_thumbnail(
    transport: &dyn HttpTransport,
    token: &str,
    video_id: &str,
    thumbnail: &Thumbnail,
) -> Json {
    let url = format!("{THUMBNAIL_URL}?videoId={video_id}&uploadType=media");
    let headers = bearer_headers(token, vec![("Content-Type", thumbnail.content_type)]);
    let outcome = request_with_headers(transport, "POST", &url, headers, thumbnail.bytes.clone())
        .and_then(|(status, _headers, body)| {
            if (200..300).contains(&status) {
                Ok(())
            } else {
                Err(youtube_error(status, &body))
            }
        });
    match outcome {
        Ok(()) => Json::object(vec![("status", Json::string("set"))]),
        Err(error) => Json::object(vec![
            ("status", Json::string("failed")),
            ("code", Json::string(&error.code)),
            ("message", Json::string(&error.message)),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::quota_wait_from;

    const DAY: u64 = 86_400;

    #[test]
    fn quota_wait_ends_at_the_next_pacific_midnight() {
        let utc_midnight = 20_000 * DAY;
        assert_eq!(quota_wait_from(utc_midnight), 8 * 3600);
        assert_eq!(quota_wait_from(utc_midnight + 8 * 3600), DAY);
        assert_eq!(quota_wait_from(utc_midnight + 8 * 3600 - 10), 60);
        assert_eq!(quota_wait_from(utc_midnight + 20 * 3600), 12 * 3600);
    }
}
