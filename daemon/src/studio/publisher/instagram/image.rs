//! Instagram single-image container.

use crate::json::Json;
use crate::provider::HttpTransport;

use super::super::{PublishError, PublishRequest, TokenBundle};
use super::{caption_of, post_container, public_media_url};

pub(super) fn create_image_container(
    token: &TokenBundle,
    user_id: &str,
    request: &PublishRequest<'_>,
    transport: &dyn HttpTransport,
) -> Result<String, PublishError> {
    let slides = request
        .media
        .and_then(|media| media.get("slides"))
        .and_then(Json::as_array)
        .ok_or_else(|| {
            PublishError::invalid("slides_required", "Instagram image post needs one image")
        })?;
    let [slide] = slides else {
        return Err(PublishError::invalid(
            "slide_count_out_of_range",
            "Instagram image post needs exactly one image",
        ));
    };
    let raw_url = slide.get("public_url").and_then(Json::as_str).unwrap_or("");
    let mut fields = vec![
        ("image_url", public_media_url(raw_url, "Instagram image")?),
        ("caption", caption_of(request)),
    ];
    if crate::studio::provenance::is_synthetic_request(request) {
        fields.push(("is_ai_generated", "true".to_string()));
    }
    post_container(token, user_id, &fields, transport, "Instagram image")
}
