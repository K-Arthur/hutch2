//! Free helpers for project creation, probing and timeline construction.

use std::collections::BTreeSet;
use std::path::Path;

use crate::json::Json;
use crate::media::util::{
    bad_request, error, optional_string, reject_unknown, string_field, u64_field,
};
use crate::media::{RouteError, validate};

pub(super) struct AssetInput {
    pub(super) id: Option<String>,
    pub(super) path: String,
    pub(super) kind: Option<String>,
}

pub(super) fn parse_name(body: &Json) -> Result<Option<String>, RouteError> {
    match body.get("name") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => {
            if text.chars().count() > 120 || text.contains('\0') {
                return Err(bad_request(
                    "invalid_project",
                    "name is too long or malformed",
                ));
            }
            Ok(Some(text.clone()))
        }
        Some(_) => Err(bad_request("invalid_project", "name must be a string")),
    }
}

pub(super) fn parse_asset_inputs(body: &Json) -> Result<Vec<AssetInput>, RouteError> {
    let items = body
        .get("assets")
        .and_then(Json::as_array)
        .ok_or_else(|| bad_request("invalid_project", "assets must be an array"))?;
    if items.is_empty() || items.len() > 64 {
        return Err(bad_request(
            "invalid_project",
            "assets must contain 1..=64 entries",
        ));
    }
    let mut inputs = Vec::new();
    for item in items {
        reject_unknown(item, &["id", "path", "kind"], "asset source")?;
        let path = string_field(item, "path", "asset source")?;
        let kind = optional_string(item, "kind", "asset source")?;
        if let Some(kind) = &kind
            && !matches!(kind.as_str(), "video" | "audio")
        {
            return Err(bad_request(
                "invalid_project",
                "asset kind must be video or audio",
            ));
        }
        inputs.push(AssetInput {
            id: optional_string(item, "id", "asset source")?,
            path,
            kind,
        });
    }
    Ok(inputs)
}

pub(super) fn resolve_asset_id(
    explicit: Option<String>,
    index: usize,
    used: &mut BTreeSet<String>,
) -> Result<String, RouteError> {
    if let Some(id) = explicit {
        if !validate::valid_id(&id) || !used.insert(id.clone()) {
            return Err(bad_request(
                "invalid_project",
                "asset id is invalid or duplicated",
            ));
        }
        return Ok(id);
    }
    let mut candidate = format!("a{}", index + 1);
    let mut suffix = 1;
    while !used.insert(candidate.clone()) {
        suffix += 1;
        candidate = format!("a{}_{suffix}", index + 1);
    }
    Ok(candidate)
}

pub(super) fn validate_silence_options(
    threshold_db: Option<f64>,
    min_silence_ms: Option<u64>,
) -> Result<(), RouteError> {
    if let Some(value) = threshold_db
        && !(-80.0..0.0).contains(&value)
    {
        return Err(bad_request(
            "invalid_operation",
            "threshold_db must be between -80 and 0",
        ));
    }
    if let Some(value) = min_silence_ms
        && !(10..=10_000).contains(&value)
    {
        return Err(bad_request(
            "invalid_operation",
            "min_silence_ms must be 10..=10000",
        ));
    }
    Ok(())
}

pub(super) fn base_video_track(doc: &Json) -> Result<&Json, RouteError> {
    let tracks = doc
        .get("tracks")
        .and_then(Json::as_array)
        .ok_or_else(|| bad_request("invalid_project", "tracks missing"))?;
    tracks
        .iter()
        .find(|track| track.get("kind").and_then(Json::as_str) == Some("video"))
        .ok_or_else(|| bad_request("empty_timeline", "project has no video track"))
}

pub(super) fn map_clip_silences(
    clip: &Json,
    analysis: &Json,
    mapped: &mut Vec<Json>,
) -> Result<(), RouteError> {
    let source_in = u64_field(clip, "source_in_us", "clip")?;
    let source_out = u64_field(clip, "source_out_us", "clip")?;
    let timeline_in = u64_field(clip, "timeline_in_us", "clip")?;
    let Some(items) = analysis.get("silences").and_then(Json::as_array) else {
        return Ok(());
    };
    for item in items {
        let start = item.get("start_us").and_then(Json::as_u64).unwrap_or(0);
        let end = item.get("end_us").and_then(Json::as_u64).unwrap_or(0);
        let overlap_start = start.max(source_in);
        let overlap_end = end.min(source_out);
        if overlap_end > overlap_start {
            mapped.push(Json::object(vec![
                (
                    "start_us",
                    Json::from(timeline_in + (overlap_start - source_in)),
                ),
                (
                    "end_us",
                    Json::from(timeline_in + (overlap_end - source_in)),
                ),
            ]));
        }
    }
    Ok(())
}

pub(super) fn parse_canvas(value: Option<&Json>) -> Result<Json, RouteError> {
    let mut width = 1920u64;
    let mut height = 1080u64;
    let mut fps = "30/1".to_string();
    if let Some(canvas) = value
        && !matches!(canvas, Json::Null)
    {
        reject_unknown(canvas, &["width", "height", "fps"], "canvas")?;
        if let Some(item) = canvas.get("width") {
            width = item
                .as_u64()
                .filter(|number| (2..=8192).contains(number))
                .ok_or_else(|| bad_request("invalid_project", "canvas.width out of range"))?;
        }
        if let Some(item) = canvas.get("height") {
            height = item
                .as_u64()
                .filter(|number| (2..=8192).contains(number))
                .ok_or_else(|| bad_request("invalid_project", "canvas.height out of range"))?;
        }
        if let Some(item) = canvas.get("fps")
            && !matches!(item, Json::Null)
        {
            fps = item
                .as_str()
                .ok_or_else(|| bad_request("invalid_project", "canvas.fps must be a string"))?
                .to_string();
        }
    }
    Ok(Json::object(vec![
        (
            "width",
            Json::from(u32::try_from(width).unwrap_or(u32::MAX)),
        ),
        (
            "height",
            Json::from(u32::try_from(height).unwrap_or(u32::MAX)),
        ),
        ("fps", Json::string(fps)),
    ]))
}

pub(super) fn build_asset(
    workspace: &Path,
    resolved: &Path,
    probe: &Json,
    requested_kind: Option<&str>,
) -> Result<(Json, String, u64), RouteError> {
    let duration = probe
        .get("duration_us")
        .and_then(Json::as_u64)
        .filter(|value| *value > 0)
        .ok_or_else(|| error(502, "media_probe_invalid", "probe result has no duration"))?;
    let video = probe
        .get("video")
        .filter(|value| value.as_object().is_some());
    let audio = probe
        .get("audio")
        .filter(|value| value.as_object().is_some());
    let kind = asset_kind(requested_kind, video.is_some(), audio.is_some())?;
    let relative = relative_asset_path(workspace, resolved)?;
    let sha256 = crate::sha256::sha256_file(resolved).map_err(|err| {
        error(
            500,
            "asset_hash_failed",
            format!("cannot hash asset: {err}"),
        )
    })?;
    let entries = asset_entries(
        &kind,
        relative,
        sha256,
        duration,
        probe,
        video,
        audio.is_some(),
    );
    Ok((Json::Object(entries), kind, duration))
}

pub(super) fn asset_kind(
    requested: Option<&str>,
    has_video: bool,
    has_audio: bool,
) -> Result<String, RouteError> {
    match requested {
        Some("video") if !has_video => Err(bad_request(
            "unsupported_media",
            "source has no video stream",
        )),
        Some("audio") if !has_audio => Err(bad_request(
            "unsupported_media",
            "source has no audio stream",
        )),
        Some(kind) => Ok(kind.to_string()),
        None if has_video => Ok("video".to_string()),
        None if has_audio => Ok("audio".to_string()),
        None => Err(bad_request(
            "unsupported_media",
            "source has no media streams",
        )),
    }
}

pub(super) fn relative_asset_path(workspace: &Path, resolved: &Path) -> Result<String, RouteError> {
    resolved
        .strip_prefix(workspace)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .map_err(|_| bad_request("path_outside_workspace", "asset resolves outside workspace"))
}

pub(super) fn asset_entries(
    kind: &str,
    relative: String,
    sha256: String,
    duration: u64,
    probe: &Json,
    video: Option<&Json>,
    has_audio: bool,
) -> Vec<(String, Json)> {
    let mut entries = vec![
        ("kind".to_string(), Json::string(kind)),
        ("path".to_string(), Json::string(relative)),
        ("sha256".to_string(), Json::string(sha256)),
        ("duration_us".to_string(), Json::from(duration)),
        (
            "codecs".to_string(),
            probe
                .get("codecs")
                .cloned()
                .unwrap_or(Json::Array(Vec::new())),
        ),
        ("has_audio".to_string(), Json::from(has_audio)),
    ];
    if let Some(vfr) = probe.get("vfr").and_then(Json::as_bool) {
        entries.push(("vfr".to_string(), Json::from(vfr)));
    }
    if let Some(video) = video {
        if let Some(width) = video.get("width").and_then(Json::as_u64) {
            entries.push(("width".to_string(), Json::from(width)));
        }
        if let Some(height) = video.get("height").and_then(Json::as_u64) {
            entries.push(("height".to_string(), Json::from(height)));
        }
        if let Some(fps) = video.get("fps").and_then(Json::as_str) {
            entries.push(("fps".to_string(), Json::string(fps)));
        }
        if let Some(pix_fmt) = video.get("pix_fmt").and_then(Json::as_str) {
            entries.push(("pix_fmt".to_string(), Json::string(pix_fmt)));
        }
        if let Some(hdr) = video.get("hdr").and_then(Json::as_bool) {
            entries.push(("hdr".to_string(), Json::from(hdr)));
        }
    }
    entries
}

pub(super) fn track_json(id: &str, kind: &str, assets: &[(String, u64)], prefix: &str) -> Json {
    let mut cursor = 0u64;
    let mut clips = Vec::new();
    for (index, (asset, duration)) in assets.iter().enumerate() {
        clips.push(Json::object(vec![
            ("id", Json::string(format!("{prefix}_{}", index + 1))),
            ("asset", Json::string(asset)),
            ("source_in_us", Json::from(0)),
            ("source_out_us", Json::from(*duration)),
            ("timeline_in_us", Json::from(cursor)),
        ]));
        cursor += duration;
    }
    Json::object(vec![
        ("id", Json::string(id)),
        ("kind", Json::string(kind)),
        ("clips", Json::Array(clips)),
    ])
}
