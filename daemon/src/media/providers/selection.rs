//! Independent media-provider selection and per-account verification records.
//!
//! Selection never grants access by itself: each selected provider must also
//! have a stored account whose live check passed before generation is enabled.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths::write_atomic;
use crate::time::now_rfc3339;

use super::capabilities::MediaCapability;
use super::catalog;

pub const SCHEMA_VERSION: &str = crate::versions::MEDIA_PROVIDER_SCHEMA_VERSION;

/// Roles a person can select a provider for. Each role maps to the capability
/// a provider must support; a provider is never selected for an unsupported
/// operation.
pub const ROLES: [(&str, MediaCapability); 5] = [
    ("image", MediaCapability::ImageGeneration),
    ("video", MediaCapability::VideoTextToVideo),
    ("speech", MediaCapability::SpeechSynthesis),
    ("transcription", MediaCapability::Transcription),
    ("music", MediaCapability::MusicGeneration),
];

pub fn role_capability(role: &str) -> Option<MediaCapability> {
    if role == "video" {
        return Some(MediaCapability::VideoImageToVideo);
    }
    ROLES
        .iter()
        .find(|(name, _)| *name == role)
        .map(|(_, capability)| *capability)
}

pub fn provider_fits_role(provider: &super::model::MediaProvider, role: &str) -> bool {
    match role {
        "video" => {
            provider.selectable(MediaCapability::VideoTextToVideo)
                || provider.selectable(MediaCapability::VideoImageToVideo)
                || provider.selectable(MediaCapability::VideoExtension)
                || provider.selectable(MediaCapability::VideoEditing)
        }
        other => role_capability(other).is_some_and(|capability| provider.selectable(capability)),
    }
}

fn selection_path(app_data: &Path) -> PathBuf {
    app_data
        .join("media")
        .join("providers")
        .join("selection.json")
}

fn verification_path(app_data: &Path) -> PathBuf {
    app_data
        .join("media")
        .join("providers")
        .join("verification.json")
}

fn empty_selection() -> Json {
    let mut entries = vec![("schema_version", Json::string(SCHEMA_VERSION))];
    for (role, _) in ROLES {
        entries.push((role, Json::Null));
    }
    Json::object(entries)
}

/// Load the selection document; missing file is an empty selection.
pub fn load_selection(app_data: &Path) -> Result<Json, String> {
    let path = selection_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(empty_selection()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text)
        .map_err(|error| format!("media selection is not valid JSON: {error}"))?;
    validate_selection(&value)?;
    Ok(value)
}

pub fn validate_selection(value: &Json) -> Result<(), String> {
    let entries = value
        .as_object()
        .ok_or_else(|| "media selection must be an object".to_string())?;
    for (key, _) in entries {
        if key != "schema_version" && !ROLES.iter().any(|(role, _)| role == key) {
            return Err(format!("media selection has unknown role {key}"));
        }
    }
    if value.get("schema_version").and_then(Json::as_str) != Some(SCHEMA_VERSION) {
        return Err(format!(
            "media selection schema_version must be {SCHEMA_VERSION}"
        ));
    }
    for (role, _) in ROLES {
        match value.get(role) {
            None | Some(Json::Null) => {}
            Some(Json::String(id)) => {
                let provider = catalog::find(id)
                    .ok_or_else(|| format!("media selection {role} names unknown provider {id}"))?;
                if !provider_fits_role(provider, role) {
                    return Err(format!(
                        "media provider {} does not support the {role} role",
                        provider.id
                    ));
                }
            }
            Some(_) => {
                return Err(format!(
                    "media selection {role} must be a provider id or null"
                ));
            }
        }
    }
    Ok(())
}

/// Validate and save a selection, returning the stored document.
pub fn save_selection(app_data: &Path, requested: &Json) -> Result<Json, String> {
    let mut next = load_selection(app_data)?;
    let patch = requested
        .as_object()
        .ok_or_else(|| "media selection update must be an object".to_string())?;
    let Json::Object(entries) = &mut next else {
        return Err("media selection must be an object".to_string());
    };
    for (key, value) in patch {
        if key == "schema_version" {
            continue;
        }
        if !ROLES.iter().any(|(role, _)| role == key) {
            return Err(format!("media selection has unknown role {key}"));
        }
        if let Some(slot) = entries.iter_mut().find(|(name, _)| name == key) {
            slot.1 = value.clone();
        }
    }
    validate_selection(&next)?;
    let path = selection_path(app_data);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    write_atomic(&path, &format!("{next}\n"))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(next)
}

/// Selected provider id for one role, if any.
pub fn selected(app_data: &Path, role: &str) -> Result<Option<String>, String> {
    let selection = load_selection(app_data)?;
    Ok(selection
        .get(role)
        .and_then(Json::as_str)
        .map(str::to_string))
}

fn empty_verification() -> Json {
    Json::object(vec![
        ("schema_version", Json::string(SCHEMA_VERSION)),
        ("entries", Json::Array(Vec::new())),
    ])
}

fn load_verification(app_data: &Path) -> Result<Json, String> {
    let path = verification_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(empty_verification());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text)
        .map_err(|error| format!("provider verification is not valid JSON: {error}"))?;
    if value.as_object().is_none() {
        return Err("provider verification must be an object".to_string());
    }
    Ok(value)
}

fn store_verification(app_data: &Path, doc: &Json) -> Result<(), String> {
    let path = verification_path(app_data);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    write_atomic(&path, &format!("{doc}\n"))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Proof that one account passed a live connection check.
pub fn record_verified(
    app_data: &Path,
    provider: &str,
    account_id: &str,
    method: &str,
    detail: Json,
) -> Result<Json, String> {
    let mut doc = load_verification(app_data)?;
    let entry = Json::object(vec![
        ("provider", Json::string(provider)),
        ("account_id", Json::string(account_id)),
        ("method", Json::string(method)),
        ("verified_at", Json::string(now_rfc3339())),
        ("detail", detail),
    ]);
    let entries = match &mut doc {
        Json::Object(entries) => entries,
        _ => return Err("provider verification must be an object".to_string()),
    };
    let list = match entries.iter_mut().find(|(key, _)| key == "entries") {
        Some((_, Json::Array(items))) => items,
        _ => {
            entries.push(("entries".to_string(), Json::Array(Vec::new())));
            match entries.last_mut() {
                Some((_, Json::Array(items))) => items,
                _ => return Err("provider verification entries malformed".to_string()),
            }
        }
    };
    list.retain(|item| {
        !(item.get("provider").and_then(Json::as_str) == Some(provider)
            && item.get("account_id").and_then(Json::as_str) == Some(account_id))
    });
    list.push(entry.clone());
    store_verification(app_data, &doc)?;
    Ok(entry)
}

pub fn clear_verified(app_data: &Path, provider: &str, account_id: &str) -> Result<(), String> {
    let mut doc = load_verification(app_data)?;
    if let Json::Object(entries) = &mut doc
        && let Some((_, Json::Array(items))) = entries.iter_mut().find(|(key, _)| key == "entries")
    {
        items.retain(|item| {
            !(item.get("provider").and_then(Json::as_str) == Some(provider)
                && item.get("account_id").and_then(Json::as_str) == Some(account_id))
        });
        store_verification(app_data, &doc)?;
    }
    Ok(())
}

/// The verification entry for one account, when it exists.
pub fn verification_for(app_data: &Path, provider: &str, account_id: &str) -> Option<Json> {
    let doc = load_verification(app_data).ok()?;
    doc.get("entries")
        .and_then(Json::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| {
                    item.get("provider").and_then(Json::as_str) == Some(provider)
                        && item.get("account_id").and_then(Json::as_str) == Some(account_id)
                })
                .cloned()
        })
}

fn endpoints_path(app_data: &Path) -> PathBuf {
    app_data
        .join("media")
        .join("providers")
        .join("endpoints.json")
}

/// Operator-configured endpoint for one provider (currently ComfyUI).
pub fn endpoint_for(app_data: &Path, provider_id: &str) -> Option<String> {
    let text = std::fs::read_to_string(endpoints_path(app_data)).ok()?;
    let value = json::parse(&text).ok()?;
    value
        .get(provider_id)
        .and_then(Json::as_str)
        .map(str::to_string)
}

pub fn set_endpoint(app_data: &Path, provider_id: &str, base_url: &str) -> Result<(), String> {
    let mut entries: Vec<(String, Json)> = std::fs::read_to_string(endpoints_path(app_data))
        .ok()
        .and_then(|text| json::parse(&text).ok())
        .and_then(|value| value.as_object().map(<[(String, Json)]>::to_vec))
        .unwrap_or_default();
    entries.retain(|(key, _)| key != provider_id);
    entries.push((provider_id.to_string(), Json::string(base_url)));
    let path = endpoints_path(app_data);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    write_atomic(&path, &format!("{}\n", Json::Object(entries)))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}
