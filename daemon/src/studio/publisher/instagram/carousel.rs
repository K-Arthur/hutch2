//! Instagram carousel container creation: child containers then parent.

use crate::json::Json;
use crate::provider::HttpTransport;

use super::super::http_util::{adapter_error, json_string};
use super::{caption_of, graph_form_post, public_media_url, wait_finished};
use crate::studio::publisher::{PublishError, PublishErrorKind, PublishRequest, TokenBundle};

const GRAPH_BASE: &str = "https://graph.instagram.com/v26.0";

pub(super) fn create_carousel_container(
    token: &TokenBundle,
    user_id: &str,
    request: &PublishRequest<'_>,
    transport: &dyn HttpTransport,
) -> Result<String, PublishError> {
    let access = token.access_token()?;
    let slides = carousel_slides(request)?;
    let children = create_children(access, user_id, slides, transport)?;
    let joined = children.join(",");
    let caption = caption_of(request);
    let url = format!("{GRAPH_BASE}/{user_id}/media");
    let mut fields = vec![
        ("media_type", "CAROUSEL"),
        ("children", joined.as_str()),
        ("caption", caption.as_str()),
    ];
    if crate::studio::provenance::is_synthetic_request(request) {
        fields.push(("is_ai_generated", "true"));
    }
    let (status, body) = graph_form_post(access, &url, &fields, transport)?;
    if status != 200 && status != 201 {
        return Err(adapter_error("instagram", status, &body.to_string()));
    }
    json_string(&body, &["id"]).ok_or_else(|| {
        PublishError::new(
            PublishErrorKind::Permanent,
            "container_id_missing",
            "Instagram carousel replied without an id",
        )
    })
}

fn carousel_slides<'a>(request: &'a PublishRequest<'_>) -> Result<&'a [Json], PublishError> {
    let media = request.media.ok_or_else(|| {
        PublishError::invalid("slides_required", "Instagram carousel needs slides")
    })?;
    let slides = media
        .get("slides")
        .and_then(Json::as_array)
        .ok_or_else(|| {
            PublishError::invalid("slides_required", "Instagram carousel needs slides")
        })?;
    if !(2..=10).contains(&slides.len()) {
        return Err(PublishError::invalid(
            "slide_count_out_of_range",
            "Instagram carousel needs 2-10 slides",
        ));
    }
    Ok(slides)
}

fn create_children(
    access: &str,
    user_id: &str,
    slides: &[Json],
    transport: &dyn HttpTransport,
) -> Result<Vec<String>, PublishError> {
    let mut children = Vec::new();
    for slide in slides {
        let raw_url = slide.get("public_url").and_then(Json::as_str).unwrap_or("");
        let image_url = public_media_url(raw_url, "Instagram carousel slide")?;
        let url = format!("{GRAPH_BASE}/{user_id}/media");
        let (status, body) = graph_form_post(
            access,
            &url,
            &[
                ("is_carousel_item", "true"),
                ("image_url", image_url.as_str()),
            ],
            transport,
        )?;
        if status != 200 && status != 201 {
            return Err(adapter_error("instagram", status, &body.to_string()));
        }
        let child = json_string(&body, &["id"]).ok_or_else(|| {
            PublishError::new(
                PublishErrorKind::Permanent,
                "container_id_missing",
                "Instagram carousel child replied without an id",
            )
        })?;
        wait_finished(access, &child, transport)?;
        children.push(child);
    }
    Ok(children)
}
