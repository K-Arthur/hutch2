//! TikTok error mapping and publish status polling.

use crate::json::Json;
use crate::provider::HttpTransport;

use super::super::http_util::{adapter_error, bearer_headers, json_post, json_string};
use crate::studio::publisher::{PublishError, PublishErrorKind};

const STATUS_URL: &str = "https://open.tiktokapis.com/v2/post/publish/status/fetch/";
pub(super) const UNAUDITED_CODE: &str = "tiktok_unaudited_direct_post";

pub(super) fn reply_error_code(reply: &Json) -> &str {
    reply
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(Json::as_str)
        .unwrap_or("")
}

fn is_unaudited(code: &str) -> bool {
    code.to_ascii_lowercase().contains("unaudited")
}

fn unaudited_error() -> PublishError {
    PublishError::new(
        PublishErrorKind::Permanent,
        UNAUDITED_CODE,
        "TikTok requires an audited app for Direct Post; use Inbox Draft or send the video to TikTok drafts",
    )
}

/// Classify a TikTok init reply, keeping the un-audited Direct Post rejection
/// distinct so the adapter can fall back to an Inbox Draft.
pub(super) fn response_error(status: u16, reply: &Json) -> PublishError {
    if is_unaudited(reply_error_code(reply)) {
        return unaudited_error();
    }
    adapter_error("tiktok", status, &reply.to_string())
}

pub(super) fn check_tiktok_error(reply: &Json) -> Result<(), PublishError> {
    let code = reply_error_code(reply);
    if code.is_empty() || code == "ok" {
        return Ok(());
    }
    if is_unaudited(code) {
        return Err(unaudited_error());
    }
    let message = reply
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Json::as_str)
        .unwrap_or("");
    let kind = if code.contains("access_token") || code.contains("scope") {
        PublishErrorKind::AuthRequired
    } else if code.contains("rate_limit") || code.contains("quota") {
        PublishErrorKind::RateLimited
    } else {
        PublishErrorKind::Permanent
    };
    Err(PublishError::new(
        kind,
        code,
        format!("TikTok error {code}: {message}"),
    ))
}

pub(super) fn fetch_status(
    access: &str,
    publish_id: &str,
    transport: &dyn HttpTransport,
) -> Result<Json, PublishError> {
    let body = Json::object(vec![("publish_id", Json::string(publish_id))]);
    let (status, reply) = json_post(
        transport,
        STATUS_URL,
        bearer_headers(access, vec![("Content-Type", "application/json")]),
        &body,
    )?;
    if status != 200 {
        return Err(adapter_error("tiktok", status, &reply.to_string()));
    }
    check_tiktok_error(&reply)?;
    let provider_status = json_string(&reply, &["data", "status"]).unwrap_or_default();
    if provider_status == "FAILED" {
        return Err(PublishError::new(
            PublishErrorKind::Permanent,
            "publish_failed",
            "TikTok reported the publish failed",
        ));
    }
    let mapped = if provider_status == "PUBLISH_COMPLETE" {
        "published"
    } else {
        "processing"
    };
    Ok(Json::object(vec![
        ("publish_id", Json::string(publish_id)),
        ("status", Json::string(mapped)),
        ("provider_status", Json::string(provider_status)),
    ]))
}
