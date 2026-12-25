//! Image part scanning and Responses content conversion.
//!
//! Remote image URLs are refused (no SSRF surface); only inline base64 data
//! URIs or Anthropic base64 image blocks are accepted.

use crate::json::Json;
use crate::provider::image::ImageBlock;

/// Scan an incoming OpenAI/Anthropic/Responses-style message for native image
/// parts and validate them. Remote URLs are refused.
pub fn message_images(message: &Json) -> Result<Vec<ImageBlock>, String> {
    let mut out = Vec::new();
    let Some(items) = message.get("content").and_then(Json::as_array) else {
        return Ok(out);
    };
    for item in items {
        if let Some(image) = image_from_part(item)? {
            out.push(image);
        }
    }
    Ok(out)
}

fn image_from_part(item: &Json) -> Result<Option<ImageBlock>, String> {
    match item.get("type").and_then(Json::as_str).unwrap_or("") {
        "image_url" => {
            let url = item
                .get("image_url")
                .and_then(|value| {
                    value
                        .get("url")
                        .and_then(Json::as_str)
                        .or_else(|| value.as_str())
                })
                .ok_or_else(|| "image_invalid: image_url part has no url".to_string())?;
            image_from_data_uri(url).map(Some)
        }
        "input_image" => {
            let url = item
                .get("image_url")
                .and_then(Json::as_str)
                .ok_or_else(|| "image_invalid: input_image part has no image_url".to_string())?;
            image_from_data_uri(url).map(Some)
        }
        "image" => {
            let source = item
                .get("source")
                .ok_or_else(|| "image_invalid: image part has no source".to_string())?;
            if source.get("type").and_then(Json::as_str) != Some("base64") {
                return Err(
                    "image_unsupported: only base64 Anthropic image blocks are accepted"
                        .to_string(),
                );
            }
            let mime = source
                .get("media_type")
                .and_then(Json::as_str)
                .ok_or_else(|| "image_invalid: image source has no media_type".to_string())?;
            let data = source
                .get("data")
                .and_then(Json::as_str)
                .ok_or_else(|| "image_invalid: image source has no data".to_string())?;
            ImageBlock::from_base64(mime, data, None).map(Some)
        }
        _ => Ok(None),
    }
}

fn image_from_data_uri(url: &str) -> Result<ImageBlock, String> {
    if !url.starts_with("data:") {
        return Err(
            "image_unsupported: remote image URLs are refused; attach a local data URI".to_string(),
        );
    }
    let (header, data) = url
        .split_once(',')
        .ok_or_else(|| "image_invalid: data URI has no comma".to_string())?;
    let mime = header
        .strip_prefix("data:")
        .and_then(|value| value.strip_suffix(";base64"))
        .ok_or_else(|| "image_invalid: data URI must be base64".to_string())?;
    ImageBlock::from_base64(mime, data, None)
}

/// Convert one OpenAI-style content value to Responses API input content.
pub fn responses_content_items(message: &Json) -> Result<Vec<Json>, String> {
    let Some(content) = message.get("content") else {
        return Ok(Vec::new());
    };
    match content {
        Json::String(text) => Ok(vec![Json::object(vec![
            ("type", Json::string("input_text")),
            ("text", Json::string(text)),
        ])]),
        Json::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                if let Ok(Some(image)) = image_from_part(item) {
                    out.push(image.responses_part());
                    continue;
                }
                let kind = item.get("type").and_then(Json::as_str).unwrap_or("");
                if matches!(kind, "text" | "input_text" | "output_text")
                    && let Some(text) = item.get("text").and_then(Json::as_str)
                {
                    out.push(Json::object(vec![
                        ("type", Json::string("input_text")),
                        ("text", Json::string(text)),
                    ]));
                }
            }
            Ok(out)
        }
        _ => Ok(Vec::new()),
    }
}
