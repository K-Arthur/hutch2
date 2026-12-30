//! Local input loading and signature sniffing for generation requests.

use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::media::RouteError;
use crate::media::util::{error, resolve_workspace_file};

use super::super::{
    LocalInput, MAX_AUDIO_BYTES, MAX_IMAGE_BYTES, MAX_REFERENCE_IMAGES, MAX_VIDEO_BYTES,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InputKind {
    Image,
    Audio,
    Video,
}

pub(super) fn load_reference_images(
    app_data: &Path,
    workspace: &Path,
    body: &Json,
) -> Result<Vec<LocalInput>, RouteError> {
    let Some(value) = body.get("reference_images") else {
        return Ok(Vec::new());
    };
    if matches!(value, Json::Null) {
        return Ok(Vec::new());
    }
    let items = value.as_array().ok_or_else(|| {
        error(
            400,
            "invalid_reference_images",
            "reference_images must be an array",
        )
    })?;
    if items.len() > MAX_REFERENCE_IMAGES {
        return Err(error(
            400,
            "too_many_references",
            format!("at most {MAX_REFERENCE_IMAGES} reference images are accepted"),
        ));
    }
    let mut out = Vec::new();
    for item in items {
        let raw = item.as_str().ok_or_else(|| {
            error(
                400,
                "invalid_reference_images",
                "reference image must be a path string",
            )
        })?;
        out.push(load_input(app_data, workspace, raw, InputKind::Image)?);
    }
    Ok(out)
}

pub(super) fn load_optional_input(
    app_data: &Path,
    workspace: &Path,
    body: &Json,
    key: &str,
    kind: InputKind,
) -> Result<Option<LocalInput>, RouteError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(raw)) if !raw.trim().is_empty() => {
            load_input(app_data, workspace, raw, kind).map(Some)
        }
        Some(_) => Err(error(
            400,
            "invalid_input",
            format!("{key} must be a workspace-relative path string"),
        )),
    }
}

fn load_input(
    app_data: &Path,
    workspace: &Path,
    raw: &str,
    kind: InputKind,
) -> Result<LocalInput, RouteError> {
    let resolved = resolve_workspace_file(workspace, raw, "generation input").or_else(|_| {
        resolve_app_data_file(app_data, raw).ok_or_else(|| {
            error(
                404,
                "input_missing",
                format!("generation input not found: {raw}"),
            )
        })
    })?;
    let canonical_root = std::fs::canonicalize(workspace).ok();
    let relative = canonical_root
        .as_ref()
        .and_then(|root| resolved.strip_prefix(root).ok())
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| raw.trim().to_string());
    let limit = match kind {
        InputKind::Image => MAX_IMAGE_BYTES,
        InputKind::Audio => MAX_AUDIO_BYTES,
        InputKind::Video => MAX_VIDEO_BYTES,
    };
    let metadata = std::fs::metadata(&resolved).map_err(|_| {
        error(
            404,
            "input_missing",
            format!("generation input not found: {raw}"),
        )
    })?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err(error(
            413,
            "input_too_large",
            format!("generation input exceeds {} bytes", limit),
        ));
    }
    let bytes = std::fs::read(&resolved)
        .map_err(|_| error(500, "input_unreadable", "cannot read generation input"))?;
    let (mime, extension) = sniff_input(kind, &bytes).ok_or_else(|| {
        error(
            400,
            "unsupported_input",
            format!("generation input does not look like a supported {kind:?}"),
        )
    })?;
    Ok(LocalInput {
        relative,
        bytes,
        mime: mime.to_string(),
        extension: extension.to_string(),
    })
}

fn resolve_app_data_file(app_data: &Path, raw: &str) -> Option<PathBuf> {
    if raw.contains("://") || raw.starts_with('-') || raw.contains('\0') {
        return None;
    }
    let root = std::fs::canonicalize(app_data.join("media")).ok()?;
    let candidate = Path::new(raw);
    if candidate.is_absolute() {
        return None;
    }
    let joined = root.join(candidate);
    let canonical = std::fs::canonicalize(joined).ok()?;
    (canonical.starts_with(&root) && canonical.is_file()).then_some(canonical)
}

fn sniff_input(kind: InputKind, bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.is_empty() {
        return None;
    }
    match kind {
        InputKind::Image => {
            if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                Some(("image/png", "png"))
            } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
                Some(("image/jpeg", "jpg"))
            } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
                Some(("image/webp", "webp"))
            } else {
                None
            }
        }
        InputKind::Audio => {
            if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
                Some(("audio/wav", "wav"))
            } else if bytes.starts_with(b"ID3") || bytes.starts_with(&[0xFF, 0xFB]) {
                Some(("audio/mpeg", "mp3"))
            } else if bytes.starts_with(b"OggS") {
                Some(("audio/ogg", "ogg"))
            } else if bytes.starts_with(b"fLaC") {
                Some(("audio/flac", "flac"))
            } else if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
                Some(("audio/mp4", "m4a"))
            } else if bytes.starts_with(b"\x1A\x45\xDF\xA3") {
                Some(("audio/webm", "webm"))
            } else {
                None
            }
        }
        InputKind::Video => {
            if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
                Some(("video/mp4", "mp4"))
            } else if bytes.starts_with(b"\x1A\x45\xDF\xA3") {
                Some(("video/webm", "webm"))
            } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
                Some(("video/x-msvideo", "avi"))
            } else {
                None
            }
        }
    }
}
