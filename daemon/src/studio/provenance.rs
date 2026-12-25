//! Automatic propagation of `altered_or_synthetic_content` from Hutch Edit
//! Projects and the rendered media provenance index into Studio plan items,
//! pre-flight validators, platform publishers and Export Bundles.

use std::path::Path;

use crate::json::Json;
use crate::studio::publisher::PublishRequest;
use crate::studio::util::set;

/// Return synthetic provenance metadata for a plan item if its source project,
/// rendered workspace media path, or inline media flag marks it synthetic.
pub fn detect_item_synthetic_provenance(app_data: &Path, item: &Json) -> Option<Json> {
    let media = item.get("media")?;
    if let Some(project_id) = media
        .get("source_project_id")
        .and_then(Json::as_str)
        .filter(|id| !id.is_empty())
        && let Ok(doc) = crate::media::project::load_project(app_data, project_id)
        && crate::media::provenance::project_contains_synthetic_media(&doc)
    {
        let sources = crate::media::provenance::project_synthetic_sources(&doc);
        return Some(Json::object(vec![
            ("synthetic_media", Json::from(true)),
            ("project_id", Json::string(project_id)),
            ("sources", Json::Array(sources)),
        ]));
    }
    if let Some(rel_path) = media
        .get("path")
        .and_then(Json::as_str)
        .filter(|p| !p.is_empty())
        && let Some(entry) = crate::media::provenance::lookup_path_provenance(app_data, rel_path)
    {
        return Some(entry);
    }
    if media
        .get("altered_or_synthetic_content")
        .and_then(Json::as_bool)
        == Some(true)
    {
        return Some(
            media
                .get("synthetic_provenance")
                .cloned()
                .unwrap_or_else(|| Json::object(vec![("synthetic_media", Json::from(true))])),
        );
    }
    None
}

/// Automatically stamp `media.altered_or_synthetic_content = true`,
/// `media.synthetic_provenance`, and `copy.altered_or_synthetic_content = true`
/// when synthetic provenance is detected. If the caller explicitly passed
/// `copy.altered_or_synthetic_content: false`, leave it untouched so pre-flight
/// validation rejects the attempt to strip disclosure.
pub fn propagate_synthetic_flags(app_data: &Path, item: &mut Json, preserve_explicit_false: bool) {
    let Some(provenance) = detect_item_synthetic_provenance(app_data, item) else {
        return;
    };
    if let Some(media) = item.get_mut("media") {
        set(media, "altered_or_synthetic_content", Json::from(true));
        set(media, "synthetic_provenance", provenance);
    }
    let copy_is_explicit_false = item
        .get("copy")
        .and_then(|c| c.get("altered_or_synthetic_content"))
        .and_then(Json::as_bool)
        == Some(false);
    if copy_is_explicit_false && preserve_explicit_false {
        return;
    }
    if item.get("copy").and_then(Json::as_object).is_none() {
        set(item, "copy", Json::object(vec![]));
    }
    if let Some(copy) = item.get_mut("copy") {
        set(copy, "altered_or_synthetic_content", Json::from(true));
    }
}

/// True when a publish request carries synthetic/altered content disclosure.
pub fn is_synthetic_request(request: &PublishRequest<'_>) -> bool {
    request
        .copy
        .get("altered_or_synthetic_content")
        .and_then(Json::as_bool)
        == Some(true)
        || request
            .media
            .and_then(|m| m.get("altered_or_synthetic_content"))
            .and_then(Json::as_bool)
            == Some(true)
}
