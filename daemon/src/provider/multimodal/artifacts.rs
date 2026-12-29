//! Local media artifact loading and history text capping helpers.
//!
//! Only files under `<app-data>/media/` (QC contact sheets, extracted frames,
//! thumbnails) may become image blocks. Base64 bytes never enter text tokens.

use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::provider::image::{ImageBlock, MAX_IMAGE_BYTES};
use crate::provider::multimodal::ContentBlock;

use super::parts::message_images;

/// Load a local image artifact only from `<app-data>/media/` with size/MIME
/// validation. Paths outside the media store are refused.
pub fn image_from_artifact_path(app_data: &Path, raw: &str) -> Result<ImageBlock, String> {
    let root = app_data
        .join("media")
        .canonicalize()
        .map_err(|error| format!("image_invalid: cannot resolve media root: {error}"))?;
    let resolved = PathBuf::from(raw)
        .canonicalize()
        .map_err(|error| format!("image_invalid: cannot resolve artifact {raw}: {error}"))?;
    if !resolved.starts_with(&root) {
        return Err(format!(
            "image_unsupported: artifact {raw} is outside the media store"
        ));
    }
    let mime = match resolved
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => {
            return Err(format!(
                "image_unsupported: unsupported artifact type {raw}"
            ));
        }
    };
    let size = std::fs::metadata(&resolved)
        .map_err(|error| format!("image_invalid: cannot stat artifact: {error}"))?
        .len();
    if size > MAX_IMAGE_BYTES as u64 {
        return Err(format!(
            "image_too_large: artifact {raw} is {size} bytes, limit is {MAX_IMAGE_BYTES}"
        ));
    }
    let bytes = std::fs::read(&resolved)
        .map_err(|error| format!("image_invalid: cannot read artifact: {error}"))?;
    let encoded = crate::provider::image::encode_base64(&bytes);
    ImageBlock::from_base64(mime, &encoded, None)
}

/// Compact text markers for images in a message; never includes base64.
pub fn image_markers(message: &Json) -> Vec<String> {
    message_images(message)
        .map(|images| images.iter().map(ImageBlock::marker).collect())
        .unwrap_or_else(|_| vec!["[image rejected by guardrails]".to_string()])
}

/// Cap text in a tool message while keeping native image parts intact.
/// Text-only messages keep the historical string content/truncation shape.
pub fn cap_message_content(message: &Json, max_bytes: usize) -> Json {
    if let Some(text) = message.get("content").and_then(Json::as_str) {
        if text.len() <= max_bytes {
            return message.clone();
        }
        return cap_text_string(message, text, max_bytes);
    }
    let Some(items) = message.get("content").and_then(Json::as_array) else {
        return message.clone();
    };
    let has_images = items.iter().any(is_image_part);
    if !has_images {
        let text = items
            .iter()
            .filter_map(item_text)
            .collect::<Vec<_>>()
            .join("");
        if text.len() <= max_bytes {
            return message.clone();
        }
        return cap_text_string(message, &text, max_bytes);
    }
    let mut remaining = max_bytes;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if is_image_part(item) {
            out.push(item.clone());
            continue;
        }
        let Some(text) = item_text(item) else {
            out.push(item.clone());
            continue;
        };
        if remaining == 0 {
            continue;
        }
        if text.len() <= remaining {
            remaining -= text.len();
            out.push(item.clone());
            continue;
        }
        let cut = char_boundary(text, remaining);
        let mut capped = item.clone();
        if let Json::Object(entries) = &mut capped
            && let Some((_, value)) = entries.iter_mut().find(|(key, _)| key == "text")
        {
            *value = Json::string(format!(
                "{}\n[truncated: kept={} of {} bytes]",
                &text[..cut],
                cut,
                text.len()
            ));
        }
        out.push(capped);
        remaining = 0;
    }
    set_message_content(message, Json::Array(out))
}

fn cap_text_string(message: &Json, text: &str, max_bytes: usize) -> Json {
    let cut = char_boundary(text, max_bytes);
    set_message_content(
        message,
        Json::string(format!(
            "{}\n[truncated: kept={} of {} bytes]",
            &text[..cut],
            cut,
            text.len()
        )),
    )
}

fn is_image_part(item: &Json) -> bool {
    matches!(
        item.get("type").and_then(Json::as_str),
        Some("image_url" | "image" | "input_image")
    )
}

fn item_text(item: &Json) -> Option<&str> {
    if is_image_part(item) {
        return None;
    }
    item.get("text").and_then(Json::as_str)
}

fn char_boundary(text: &str, max_bytes: usize) -> usize {
    let mut cut = max_bytes.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    cut
}

fn set_message_content(message: &Json, content: Json) -> Json {
    let Json::Object(mut entries) = message.clone() else {
        return message.clone();
    };
    if let Some(entry) = entries.iter_mut().find(|(key, _)| key == "content") {
        entry.1 = content;
    } else {
        entries.push(("content".to_string(), content));
    }
    Json::Object(entries)
}

/// Collect validated images referenced by a local tool result JSON (for
/// example `delivery_check` contact sheets) into content blocks. The newest
/// images win when a result names more than one model turn allows; omitted
/// images are reported in text rather than silently dropped.
pub fn result_artifact_blocks(app_data: &Path, value: &Json) -> Vec<ContentBlock> {
    let mut paths = Vec::new();
    collect_image_paths(value, &mut paths);
    let mut unique: Vec<String> = Vec::new();
    for path in paths {
        if !unique.contains(&path) {
            unique.push(path);
        }
    }
    let total = unique.len();
    let start = total.saturating_sub(crate::provider::image::MAX_IMAGES_PER_TURN);
    let mut blocks = Vec::new();
    if start > 0 {
        blocks.push(ContentBlock::Text(format!(
            "[image artifacts omitted: {} earlier image(s) kept out of this turn]",
            start
        )));
    }
    for path in &unique[start..] {
        match image_from_artifact_path(app_data, path) {
            Ok(image) => blocks.push(ContentBlock::Image(image)),
            Err(error) => blocks.push(ContentBlock::Text(format!(
                "[image artifact rejected: {error}]"
            ))),
        }
    }
    super::validate_blocks(&blocks).unwrap_or(blocks)
}

fn collect_image_paths(value: &Json, out: &mut Vec<String>) {
    match value {
        Json::Object(entries) => {
            for (key, item) in entries {
                if matches!(
                    key.as_str(),
                    "contact_sheet" | "contact_sheets" | "frame_path" | "thumbnail_path"
                ) {
                    push_paths(item, out);
                } else {
                    collect_image_paths(item, out);
                }
            }
        }
        Json::Array(items) => {
            for item in items {
                collect_image_paths(item, out);
            }
        }
        _ => {}
    }
}

fn push_paths(value: &Json, out: &mut Vec<String>) {
    match value {
        Json::String(text) => out.push(text.clone()),
        Json::Array(items) => {
            for item in items {
                if let Some(text) = item.as_str() {
                    out.push(text.to_string());
                }
            }
        }
        _ => {}
    }
}
