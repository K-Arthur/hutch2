//! TikTok photo carousel direct post (PULL_FROM_URL, domain-verified URLs only).

use crate::json::Json;
use crate::provider::HttpTransport;

use super::super::http_util::{adapter_error, bearer_headers, json_post, json_string};
use super::direct_post_info;
use super::status::check_tiktok_error;
use crate::studio::publisher::{
    PublishError, PublishErrorKind, PublishReceipt, PublishRequest, ReceiptStatus,
};

const INIT_PHOTO: &str = "https://open.tiktokapis.com/v2/post/publish/content/init/";

pub(super) fn publish_carousel(
    access: &str,
    request: &PublishRequest<'_>,
    transport: &dyn HttpTransport,
) -> Result<PublishReceipt, PublishError> {
    if request.publish_mode != "direct" {
        return Err(PublishError::invalid(
            "inbox_unsupported_for_carousel",
            "TikTok photo carousels require direct post with a domain-verified URL",
        ));
    }
    let photo_images = carousel_images(request)?;
    let post_info = direct_post_info(request)?;
    let body = Json::object(vec![
        ("media_type", Json::string("PHOTO")),
        ("post_mode", Json::string("DIRECT_POST")),
        ("post_info", post_info),
        (
            "source_info",
            Json::object(vec![
                ("source", Json::string("PULL_FROM_URL")),
                ("photo_cover_index", Json::from(0)),
                ("photo_images", Json::Array(photo_images)),
            ]),
        ),
    ]);
    let (status, reply) = json_post(
        transport,
        INIT_PHOTO,
        bearer_headers(access, vec![("Content-Type", "application/json")]),
        &body,
    )?;
    if status != 200 {
        return Err(adapter_error("tiktok", status, &reply.to_string()));
    }
    check_tiktok_error(&reply)?;
    let publish_id = json_string(&reply, &["data", "publish_id"]).unwrap_or_default();
    Ok(PublishReceipt {
        publish_id,
        post_url: None,
        status: ReceiptStatus::Published,
        metadata: Json::object(vec![
            ("direct_post", Json::from(true)),
            ("carousel", Json::from(true)),
            ("api_base", Json::string("https://open.tiktokapis.com/v2")),
        ]),
    })
}

fn carousel_images(request: &PublishRequest<'_>) -> Result<Vec<Json>, PublishError> {
    let media = request
        .media
        .ok_or_else(|| PublishError::invalid("slides_required", "TikTok carousel needs slides"))?;
    let slides = media
        .get("slides")
        .and_then(Json::as_array)
        .ok_or_else(|| PublishError::invalid("slides_required", "TikTok carousel needs slides"))?;
    let mut images = Vec::new();
    for slide in slides {
        let url = slide.get("public_url").and_then(Json::as_str).unwrap_or("");
        if !url.to_ascii_lowercase().starts_with("https://") {
            return Err(PublishError::new(
                PublishErrorKind::StagingRequired,
                "staging_required",
                "TikTok carousel slides need domain-verified HTTPS public URLs",
            ));
        }
        images.push(Json::string(url));
    }
    Ok(images)
}
