//! Content plan, item and approval model for Creator Studio. Documents are
//! JSON so missing optional fields never break existing files; every write is
//! shape-checked first.

mod normalize;
mod patch;
mod plan;

pub use normalize::{
    approval_pending, normalize_item, normalize_schedule, provider_default, valid_timezone,
};
pub use patch::apply_patch;
pub use plan::{
    new_campaign, new_plan, new_schedule_policy, normalize_auto_publish, normalize_source_asset,
};

use crate::json::Json;
use crate::sha256::sha256_hex;
use crate::studio::platform::Platform;
use crate::studio::util::{RouteError, as_object, bad_request, set, valid_id};

pub const SCHEMA_VERSION: &str = crate::versions::STUDIO_PLAN_SCHEMA_VERSION;
pub const ITEM_STATES: [&str; 9] = [
    "idea",
    "draft",
    "review",
    "scheduled",
    "publishing",
    "published",
    "drafted_in_app",
    "failed",
    "missed",
];
pub const PUBLISH_MODES: [&str; 4] = ["direct", "inbox", "export", "dry_run"];

pub fn find_item<'a>(doc: &'a Json, item_id: &str) -> Option<&'a Json> {
    doc.get("items")
        .and_then(Json::as_array)?
        .iter()
        .find(|item| item.get("item_id").and_then(Json::as_str) == Some(item_id))
}

pub fn find_item_mut<'a>(doc: &'a mut Json, item_id: &str) -> Option<&'a mut Json> {
    let Some(Json::Array(items)) = doc.get_mut("items") else {
        return None;
    };
    items
        .iter_mut()
        .find(|item| item.get("item_id").and_then(Json::as_str) == Some(item_id))
}

pub fn replace_item(doc: &mut Json, item: Json) {
    let Some(item_id) = item
        .get("item_id")
        .and_then(Json::as_str)
        .map(str::to_string)
    else {
        return;
    };
    if let Some(slot) = find_item_mut(doc, &item_id) {
        *slot = item;
    }
}

pub fn item_state(item: &Json) -> &str {
    item.get("state").and_then(Json::as_str).unwrap_or("idea")
}

pub fn set_state(item: &mut Json, state: &str) {
    set(item, "state", Json::string(state));
}

pub fn compute_content_hash(item: &Json) -> String {
    let canonical = Json::object(vec![
        (
            "item_id",
            item.get("item_id").cloned().unwrap_or(Json::Null),
        ),
        (
            "platform",
            item.get("platform").cloned().unwrap_or(Json::Null),
        ),
        (
            "account_id",
            item.get("account_id").cloned().unwrap_or(Json::Null),
        ),
        (
            "source_asset_id",
            item.get("source_asset_id").cloned().unwrap_or(Json::Null),
        ),
        (
            "publish_mode",
            item.get("publish_mode").cloned().unwrap_or(Json::Null),
        ),
        ("media", canonical_media(item.get("media"))),
        ("copy", canonical_copy(item.get("copy"))),
        (
            "scheduled_for",
            item.get("scheduled_for").cloned().unwrap_or(Json::Null),
        ),
        (
            "timezone",
            item.get("timezone").cloned().unwrap_or(Json::Null),
        ),
    ]);
    format!("sha256:{}", sha256_hex(canonical.to_string().as_bytes()))
}

fn canonical_media(value: Option<&Json>) -> Json {
    let Some(media) = value.filter(|v| v.as_object().is_some()) else {
        return Json::Null;
    };
    let get = |key: &str| media.get(key).cloned().unwrap_or(Json::Null);
    let slides: Vec<Json> = media
        .get("slides")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .map(|slide| {
            if let Some(path) = slide.as_str() {
                return Json::object(vec![
                    ("path", Json::string(path)),
                    ("public_url", Json::Null),
                ]);
            }
            Json::object(vec![
                ("path", slide.get("path").cloned().unwrap_or(Json::Null)),
                (
                    "public_url",
                    slide.get("public_url").cloned().unwrap_or(Json::Null),
                ),
            ])
        })
        .collect();
    let mut fields = vec![
        ("path", get("path")),
        ("sha256", get("sha256")),
        ("cover_path", get("cover_path")),
        ("public_url", get("public_url")),
        ("duration_us", get("duration_us")),
        ("width", get("width")),
        ("height", get("height")),
        ("file_size_bytes", get("file_size_bytes")),
        ("slides", Json::Array(slides)),
    ];
    push_present(&mut fields, media, &MEDIA_SETTINGS);
    Json::object(fields)
}

/// Platform-setting keys join the content hash only when present, so items
/// created before these settings existed keep their hash and approval.
const MEDIA_SETTINGS: [&str; 6] = [
    "cover_offset_ms",
    "cover_public_url",
    "cover_size_bytes",
    "video_codec",
    "audio_codec",
    "altered_or_synthetic_content",
];
const COPY_SETTINGS: [&str; 5] = [
    "tags",
    "category_id",
    "share_to_feed",
    "tiktok",
    "altered_or_synthetic_content",
];

fn push_present(fields: &mut Vec<(&'static str, Json)>, source: &Json, keys: &[&'static str]) {
    for key in keys {
        if let Some(value) = source.get(key).filter(|value| !matches!(value, Json::Null)) {
            fields.push((key, value.clone()));
        }
    }
}

fn canonical_copy(value: Option<&Json>) -> Json {
    let Some(copy) = value.filter(|v| v.as_object().is_some()) else {
        return Json::Null;
    };
    let get = |key: &str| copy.get(key).cloned().unwrap_or(Json::Null);
    let mut fields = vec![
        ("title", get("title")),
        ("description", get("description")),
        ("text", get("text")),
        ("thread", get("thread")),
        ("hashtags", get("hashtags")),
        ("chapters", get("chapters")),
        ("privacy", get("privacy")),
        ("privacy_level", get("privacy_level")),
        ("captions", get("captions")),
    ];
    push_present(&mut fields, copy, &COPY_SETTINGS);
    Json::object(fields)
}

pub fn approval_bound(item: &Json) -> bool {
    let current = compute_content_hash(item);
    let stored_ok = item
        .get("content_hash")
        .and_then(Json::as_str)
        .is_some_and(|hash| hash == current);
    let approval = item.get("approval");
    let approved = approval.and_then(|a| a.get("state")).and_then(Json::as_str) == Some("approved");
    let bound = approval
        .and_then(|a| a.get("bound_hash"))
        .and_then(Json::as_str)
        .is_some_and(|hash| hash == current);
    stored_ok && approved && bound
}

pub fn invalidate_approval(item: &mut Json) {
    set(item, "content_hash", Json::Null);
    set(item, "approval", approval_pending());
    if matches!(
        item_state(item),
        "review" | "scheduled" | "missed" | "failed"
    ) {
        set_state(item, "draft");
    }
}

pub fn validate_plan_shape(doc: &Json, plan_id: &str) -> Result<(), RouteError> {
    as_object(doc, "plan")?;
    if doc.get("schema_version").and_then(Json::as_str) != Some(SCHEMA_VERSION) {
        return Err(bad_request(
            "invalid_plan",
            format!("schema_version must be {SCHEMA_VERSION}"),
        ));
    }
    if doc.get("plan_id").and_then(Json::as_str) != Some(plan_id) {
        return Err(bad_request(
            "invalid_plan",
            "plan_id does not match the file name",
        ));
    }
    if doc
        .get("campaign")
        .and_then(|c| c.get("name"))
        .and_then(Json::as_str)
        .is_none()
    {
        return Err(bad_request("invalid_plan", "campaign.name is required"));
    }
    let items = doc
        .get("items")
        .and_then(Json::as_array)
        .ok_or_else(|| bad_request("invalid_plan", "items must be an array"))?;
    let mut seen: Vec<String> = Vec::new();
    for item in items {
        validate_item_shape(item)?;
        let id = item.get("item_id").and_then(Json::as_str).unwrap_or("");
        if seen.iter().any(|existing| existing == id) {
            return Err(bad_request(
                "invalid_plan",
                format!("duplicate item id {id}"),
            ));
        }
        seen.push(id.to_string());
    }
    Ok(())
}

fn validate_item_shape(item: &Json) -> Result<(), RouteError> {
    let item_id = item.get("item_id").and_then(Json::as_str).unwrap_or("");
    if !valid_id(item_id) {
        return Err(bad_request("invalid_plan", "item_id is malformed"));
    }
    let state = item_state(item);
    if !ITEM_STATES.contains(&state) {
        return Err(bad_request(
            "invalid_plan",
            format!("unknown item state {state}"),
        ));
    }
    let platform = item.get("platform").and_then(Json::as_str).unwrap_or("");
    if Platform::parse(platform).is_none() {
        return Err(bad_request(
            "invalid_plan",
            format!("unknown platform {platform}"),
        ));
    }
    if item.get("approval").and_then(Json::as_object).is_none()
        || item.get("provider").and_then(Json::as_object).is_none()
    {
        return Err(bad_request(
            "invalid_plan",
            "item approval and provider must be objects",
        ));
    }
    Ok(())
}

pub fn update_plan_timestamp(doc: &mut Json, now: &str) {
    set(doc, "updated_at", Json::string(now));
}

pub fn source_asset<'a>(doc: &'a Json, asset_id: &str) -> Option<&'a Json> {
    doc.get("source_assets")
        .and_then(Json::as_array)?
        .iter()
        .find(|asset| asset.get("asset_id").and_then(Json::as_str) == Some(asset_id))
}
