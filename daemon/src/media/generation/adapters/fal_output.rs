//! fal result URL, inline payload and MIME extraction helpers.

use crate::json::Json;

pub(super) fn find_url(body: &Json) -> Option<String> {
    let arrays = ["images", "videos", "audios", "outputs"];
    for key in arrays {
        if let Some(items) = body.get(key).and_then(Json::as_array)
            && let Some(url) = items.first().and_then(|item| {
                item.get("url")
                    .or_else(|| item.get("audio_url"))
                    .or_else(|| item.get("video_url"))
                    .and_then(Json::as_str)
            })
        {
            return Some(url.to_string());
        }
    }
    let singles = ["video_url", "audio_url", "image_url", "url"];
    for key in singles {
        if let Some(value) = body.get(key).and_then(Json::as_str)
            && (value.starts_with("https://") || value.starts_with("http://"))
        {
            return Some(value.to_string());
        }
    }
    for key in ["video", "audio", "image"] {
        if let Some(item) = body.get(key) {
            if let Some(url) = item.as_str().filter(|value| value.starts_with("http")) {
                return Some(url.to_string());
            }
            if let Some(url) = item.get("url").and_then(Json::as_str) {
                return Some(url.to_string());
            }
        }
    }
    None
}

pub(super) fn find_inline(body: &Json) -> Option<String> {
    for key in ["image", "audio", "video"] {
        if let Some(item) = body.get(key)
            && let Some(data) = item.get("b64_json").and_then(Json::as_str)
        {
            return Some(data.to_string());
        }
    }
    body.get("images")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("b64_json"))
        .and_then(Json::as_str)
        .map(str::to_string)
}

pub(super) fn infer_mime(url: &str, body: &Json) -> Option<String> {
    if let Some(mime) = body
        .get("content_type")
        .or_else(|| body.get("mime_type"))
        .and_then(Json::as_str)
    {
        return Some(mime.to_string());
    }
    let lower = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some("image/png".to_string())
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("image/jpeg".to_string())
    } else if lower.ends_with(".webp") {
        Some("image/webp".to_string())
    } else if lower.ends_with(".mp4") || lower.ends_with(".mov") {
        Some("video/mp4".to_string())
    } else if lower.ends_with(".mp3") {
        Some("audio/mpeg".to_string())
    } else if lower.ends_with(".wav") {
        Some("audio/wav".to_string())
    } else if lower.ends_with(".flac") {
        Some("audio/flac".to_string())
    } else {
        None
    }
}

pub(super) fn percent_in_logs(logs: &str) -> Option<f64> {
    let index = logs.rfind('%')?;
    let prefix = &logs[..index];
    let digits: String = prefix
        .chars()
        .rev()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse::<f64>().ok()
}
