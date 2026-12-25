//! Strict validation for versioned Hutch Edit Project documents.

use std::collections::BTreeSet;
use std::path::{Component, Path};

use crate::json::Json;
use crate::media::util::{as_object, bad_request};

mod tracks;

pub const SCHEMA_VERSION: &str = crate::versions::MEDIA_PROJECT_SCHEMA_VERSION;
pub const MAX_CANVAS_DIM: u32 = 8192;
pub const MAX_TIMELINE_US: u64 = 24 * 3_600 * 1_000_000;

const PROJECT_KEYS: &[&str] = &[
    "schema_version",
    "project_id",
    "name",
    "revision",
    "canvas",
    "assets",
    "tracks",
    "markers",
    "outputs",
    "metadata",
];
const CANVAS_KEYS: &[&str] = &["width", "height", "fps", "color"];
const ASSET_KEYS: &[&str] = &[
    "kind",
    "path",
    "sha256",
    "duration_us",
    "codecs",
    "width",
    "height",
    "has_audio",
    "fps",
    "vfr",
    "hdr",
    "pix_fmt",
    "provenance",
];
const MARKER_KEYS: &[&str] = &["at_us", "label"];
const OUTPUT_KEYS: &[&str] = &["id", "preset", "width", "height", "codec", "hw"];

pub fn invalid(message: impl Into<String>) -> (u16, String, String) {
    (400, "invalid_project".to_string(), message.into())
}

pub fn validate_project(doc: &Json, what: &str) -> Result<(), (u16, String, String)> {
    reject(doc, PROJECT_KEYS, what)?;
    let entries = as_object(doc, what).map_err(|_| invalid(format!("{what} must be an object")))?;
    let _ = entries;
    if doc.get("schema_version").and_then(Json::as_str) != Some(SCHEMA_VERSION) {
        return Err(invalid(format!("schema_version must be {SCHEMA_VERSION}")));
    }
    require_id(doc.get("project_id"), "project_id")?;
    if let Some(name) = doc.get("name")
        && !matches!(name, Json::Null)
    {
        let text = name
            .as_str()
            .ok_or_else(|| invalid("name must be a string"))?;
        if text.chars().count() > 120 || text.contains('\0') {
            return Err(invalid("name is too long or malformed"));
        }
    }
    let revision = doc
        .get("revision")
        .and_then(Json::as_u64)
        .filter(|value| *value >= 1)
        .ok_or_else(|| invalid("revision must be an integer >= 1"))?;
    let _ = revision;
    validate_canvas(
        doc.get("canvas")
            .ok_or_else(|| invalid("canvas is required"))?,
    )?;
    let assets = doc
        .get("assets")
        .ok_or_else(|| invalid("assets is required"))?;
    validate_assets(assets)?;
    let tracks = doc
        .get("tracks")
        .and_then(Json::as_array)
        .ok_or_else(|| invalid("tracks must be an array"))?;
    tracks::validate_tracks(tracks, assets)?;
    if let Some(markers) = doc.get("markers") {
        validate_markers(markers)?;
    }
    if let Some(outputs) = doc.get("outputs") {
        validate_outputs(outputs)?;
    }
    if let Some(metadata) = doc.get("metadata")
        && metadata.as_object().is_none()
        && !matches!(metadata, Json::Null)
    {
        return Err(invalid("metadata must be an object"));
    }
    Ok(())
}

fn validate_canvas(canvas: &Json) -> Result<(), (u16, String, String)> {
    reject(canvas, CANVAS_KEYS, "canvas")?;
    let width = canvas
        .get("width")
        .and_then(Json::as_u32)
        .ok_or_else(|| invalid("canvas.width"))?;
    let height = canvas
        .get("height")
        .and_then(Json::as_u32)
        .ok_or_else(|| invalid("canvas.height"))?;
    if width < 2 || height < 2 || width > MAX_CANVAS_DIM || height > MAX_CANVAS_DIM {
        return Err(invalid(format!(
            "canvas {width}x{height} out of range 2..={MAX_CANVAS_DIM}"
        )));
    }
    if width % 2 != 0 || height % 2 != 0 {
        return Err(invalid("canvas dimensions must be even"));
    }
    let fps = canvas
        .get("fps")
        .and_then(Json::as_str)
        .ok_or_else(|| invalid("canvas.fps must be a rational string"))?;
    let (num, den) = fps
        .split_once('/')
        .ok_or_else(|| invalid("canvas.fps must be a rational like 30/1"))?;
    let num: u64 = num.parse().map_err(|_| invalid("canvas.fps numerator"))?;
    let den: u64 = den.parse().map_err(|_| invalid("canvas.fps denominator"))?;
    if num == 0 || den == 0 || !(1..=240).contains(&(num / den).max(1)) || num > den * 240 {
        return Err(invalid("canvas.fps must be between 1 and 240"));
    }
    if let Some(color) = canvas.get("color")
        && !matches!(color, Json::Null)
    {
        let text = color
            .as_str()
            .ok_or_else(|| invalid("canvas.color must be a string"))?;
        if text.is_empty()
            || text.len() > 32
            || !text
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            return Err(invalid("canvas.color is malformed"));
        }
    }
    Ok(())
}

fn validate_assets(assets: &Json) -> Result<(), (u16, String, String)> {
    let entries = assets
        .as_object()
        .ok_or_else(|| invalid("assets must be an object"))?;
    if entries.is_empty() || entries.len() > 256 {
        return Err(invalid("assets must contain 1..=256 entries"));
    }
    for (id, asset) in entries {
        require_id(Some(&Json::string(id.clone())), "asset id")?;
        validate_asset(id, asset)?;
    }
    Ok(())
}

fn validate_asset(id: &str, asset: &Json) -> Result<(), (u16, String, String)> {
    reject(asset, ASSET_KEYS, &format!("asset {id}"))?;
    let kind = asset.get("kind").and_then(Json::as_str).unwrap_or("");
    if !matches!(kind, "video" | "audio") {
        return Err(invalid(format!("asset {id} kind must be video or audio")));
    }
    let path = asset.get("path").and_then(Json::as_str).unwrap_or("");
    if !safe_relative(path) {
        return Err((
            400,
            "path_outside_workspace".to_string(),
            format!("asset {id} path must be normalized and relative"),
        ));
    }
    let duration = asset
        .get("duration_us")
        .and_then(Json::as_u64)
        .filter(|value| *value > 0 && *value <= MAX_TIMELINE_US)
        .ok_or_else(|| invalid(format!("asset {id} duration_us out of range")))?;
    let _ = duration;
    if let Some(sha) = asset.get("sha256")
        && !matches!(sha, Json::Null)
    {
        let text = sha
            .as_str()
            .ok_or_else(|| invalid("sha256 must be a string"))?;
        if text.len() != 64 || !text.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(invalid(format!("asset {id} sha256 malformed")));
        }
    }
    if let Some(codecs) = asset.get("codecs")
        && !matches!(codecs, Json::Null)
    {
        let items = codecs
            .as_array()
            .ok_or_else(|| invalid("codecs must be an array"))?;
        if items.len() > 32 || items.iter().any(|item| item.as_str().is_none()) {
            return Err(invalid(format!("asset {id} codecs malformed")));
        }
    }
    validate_asset_dims(id, kind, asset)?;
    if let Some(prov) = asset.get("provenance").filter(|v| !matches!(v, Json::Null)) {
        validate_provenance_json(prov, &format!("asset {id}"))?;
    }
    Ok(())
}

pub(crate) fn validate_provenance_json(
    prov: &Json,
    label: &str,
) -> Result<(), (u16, String, String)> {
    reject(
        prov,
        &[
            "synthetic_media",
            "provider",
            "model",
            "prompt_hash",
            "mode",
            "resolution",
            "draft_job_id",
            "seed",
            "generated_at",
            "c2pa_present",
            "c2pa_sha256",
        ],
        label,
    )?;
    let synthetic = prov
        .get("synthetic_media")
        .and_then(Json::as_bool)
        .ok_or_else(|| {
            invalid(format!(
                "{label} provenance.synthetic_media must be boolean"
            ))
        })?;
    if synthetic {
        for key in ["provider", "model", "prompt_hash"] {
            let text = prov.get(key).and_then(Json::as_str).unwrap_or("");
            if text.trim().is_empty() {
                return Err(invalid(format!("{label} provenance.{key} is required")));
            }
        }
    }
    Ok(())
}

fn validate_asset_dims(id: &str, kind: &str, asset: &Json) -> Result<(), (u16, String, String)> {
    let width = asset.get("width").and_then(Json::as_u32);
    let height = asset.get("height").and_then(Json::as_u32);
    if kind == "video" && (width.is_none() || height.is_none()) {
        return Err(invalid(format!("video asset {id} needs width and height")));
    }
    for dim in [width, height].into_iter().flatten() {
        if dim == 0 || dim > MAX_CANVAS_DIM * 2 {
            return Err(invalid(format!("asset {id} dimensions out of range")));
        }
    }
    if let Some(value) = asset.get("has_audio")
        && !matches!(value, Json::Null | Json::Bool(_))
    {
        return Err(invalid(format!("asset {id} has_audio must be boolean")));
    }
    if let Some(value) = asset.get("fps")
        && !matches!(value, Json::Null)
        && value.as_str().is_none()
    {
        return Err(invalid(format!("asset {id} fps must be a string")));
    }
    if let Some(value) = asset.get("hdr")
        && !matches!(value, Json::Null | Json::Bool(_))
    {
        return Err(invalid(format!("asset {id} hdr must be boolean")));
    }
    if let Some(value) = asset.get("pix_fmt")
        && !matches!(value, Json::Null)
        && value
            .as_str()
            .is_none_or(|text| text.is_empty() || text.len() > 32)
    {
        return Err(invalid(format!(
            "asset {id} pix_fmt must be a short string"
        )));
    }
    Ok(())
}

fn validate_markers(value: &Json) -> Result<(), (u16, String, String)> {
    let items = value
        .as_array()
        .ok_or_else(|| invalid("markers must be an array"))?;
    if items.len() > 256 {
        return Err(invalid("too many markers"));
    }
    for item in items {
        reject(item, MARKER_KEYS, "marker")?;
        let at = item.get("at_us").and_then(Json::as_u64).unwrap_or(u64::MAX);
        let label = item.get("label").and_then(Json::as_str).unwrap_or("");
        if at > MAX_TIMELINE_US || label.trim().is_empty() || label.chars().count() > 120 {
            return Err(invalid("marker is malformed"));
        }
    }
    Ok(())
}

fn validate_outputs(value: &Json) -> Result<(), (u16, String, String)> {
    let items = value
        .as_array()
        .ok_or_else(|| invalid("outputs must be an array"))?;
    if items.len() > 16 {
        return Err(invalid("too many output presets"));
    }
    let mut ids = BTreeSet::new();
    for item in items {
        reject(item, OUTPUT_KEYS, "output")?;
        let id = item.get("id").and_then(Json::as_str).unwrap_or("");
        if !valid_id(id) || !ids.insert(id.to_string()) {
            return Err(invalid(format!("output id {id} is invalid or duplicated")));
        }
        for key in ["width", "height"] {
            if let Some(dim) = item.get(key)
                && !matches!(dim, Json::Null)
            {
                let value = dim
                    .as_u32()
                    .ok_or_else(|| invalid("output dimension must be an integer"))?;
                if !(2..=MAX_CANVAS_DIM).contains(&value) || value % 2 != 0 {
                    return Err(invalid(format!("output {id} dimensions invalid")));
                }
            }
        }
    }
    Ok(())
}

fn require_id(value: Option<&Json>, label: &str) -> Result<(), (u16, String, String)> {
    let text = value
        .and_then(Json::as_str)
        .ok_or_else(|| invalid(format!("{label} must be a string")))?;
    if valid_id(text) {
        Ok(())
    } else {
        Err(invalid(format!(
            "{label} {text:?} must use 1..=64 ASCII letters, digits, _ or -"
        )))
    }
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn safe_relative(value: &str) -> bool {
    if value.is_empty() || value.len() > 512 || value.contains('\0') || value.contains("://") {
        return false;
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return false;
    }
    let mut count = 0usize;
    for component in path.components() {
        match component {
            Component::Normal(_) => count += 1,
            _ => return false,
        }
    }
    count > 0 && count <= 16
}

fn reject(value: &Json, allowed: &[&str], what: &str) -> Result<(), (u16, String, String)> {
    let entries = value
        .as_object()
        .ok_or_else(|| bad_request("invalid_project", format!("{what} must be an object")))?;
    for (key, _) in entries {
        if !allowed.contains(&key.as_str()) {
            return Err(invalid(format!("{what}: unknown field {key}")));
        }
    }
    Ok(())
}
