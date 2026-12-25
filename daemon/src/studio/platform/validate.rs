//! Copy and media constraint checks for Creator Studio variants.

use crate::json::Json;

use super::{AdapterKind, Platform, PlatformSpec};

mod media;
mod settings;
use media::validate_media;
pub use settings::{THUMBNAIL_MAX_BYTES, extension, thumbnail_format_ok};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub code: String,
    pub field: String,
    pub message: String,
}

impl Violation {
    fn new(code: &str, field: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            field: field.to_string(),
            message: message.into(),
        }
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("code", Json::string(&self.code)),
            ("field", Json::string(&self.field)),
            ("message", Json::string(&self.message)),
        ])
    }
}

pub fn violations_json(items: &[Violation]) -> Json {
    Json::Array(items.iter().map(Violation::to_json).collect())
}

/// Validate the copy and media fields of one item against its platform spec.
pub fn validate_item(item: &Json) -> Vec<Violation> {
    let mut out = Vec::new();
    let Some(platform_name) = item.get("platform").and_then(Json::as_str) else {
        out.push(Violation::new(
            "missing_platform",
            "platform",
            "platform is required",
        ));
        return out;
    };
    let Some(platform) = Platform::parse(platform_name) else {
        out.push(Violation::new(
            "invalid_platform",
            "platform",
            format!("platform {platform_name} is not supported"),
        ));
        return out;
    };
    let spec = platform.spec();
    validate_copy(item.get("copy"), &spec, &mut out);
    validate_media(item.get("media"), &spec, &mut out);
    settings::validate_settings(
        platform,
        &spec,
        item.get("copy"),
        item.get("media"),
        &mut out,
    );
    out
}

fn validate_copy(copy: Option<&Json>, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let Some(copy) = copy.filter(|value| value.as_object().is_some()) else {
        out.push(Violation::new(
            "missing_copy",
            "copy",
            "copy object is required",
        ));
        return;
    };
    validate_title(copy, spec, out);
    validate_description(copy, spec, out);
    validate_thread(copy, spec, out);
    validate_hashtags(copy, spec, out);
    validate_chapters(copy, spec, out);
    validate_privacy(copy, out);
}

fn text_len(value: &str) -> usize {
    value.chars().count()
}

fn validate_title(copy: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let Some(limit) = spec.title_max else {
        return;
    };
    let title = copy.get("title").and_then(Json::as_str).unwrap_or("");
    if title.trim().is_empty() {
        out.push(Violation::new(
            "title_required",
            "copy.title",
            format!("{} requires a non-empty title", spec.name),
        ));
        return;
    }
    if text_len(title) > limit {
        out.push(Violation::new(
            "title_too_long",
            "copy.title",
            format!(
                "{} title is {} characters; limit is {limit}",
                spec.name,
                text_len(title)
            ),
        ));
    }
}

fn validate_description(copy: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let Some(limit) = spec.text_max else {
        return;
    };
    let text = copy
        .get("description")
        .and_then(Json::as_str)
        .or_else(|| copy.get("text").and_then(Json::as_str))
        .unwrap_or("");
    let has_thread = copy
        .get("thread")
        .and_then(Json::as_array)
        .is_some_and(|items| !items.is_empty());
    if spec.adapter == AdapterKind::Text && text.trim().is_empty() && !has_thread {
        out.push(Violation::new(
            "text_required",
            "copy.text",
            format!("{} requires post text or a thread", spec.name),
        ));
    }
    if text_len(text) > limit {
        out.push(Violation::new(
            "text_too_long",
            "copy.description",
            format!(
                "{} text is {} characters; limit is {limit}",
                spec.name,
                text_len(text)
            ),
        ));
    }
}

fn validate_thread(copy: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let Some(thread) = copy.get("thread") else {
        return;
    };
    let Some(items) = thread.as_array() else {
        out.push(Violation::new(
            "invalid_thread",
            "copy.thread",
            "thread must be an array of strings",
        ));
        return;
    };
    if items.is_empty() {
        return;
    }
    if spec.max_thread_items == 0 {
        out.push(Violation::new(
            "thread_not_supported",
            "copy.thread",
            format!("{} does not accept a thread", spec.name),
        ));
        return;
    }
    if items.len() > spec.max_thread_items {
        out.push(Violation::new(
            "thread_too_long",
            "copy.thread",
            format!(
                "{} thread has {} items; limit is {}",
                spec.name,
                items.len(),
                spec.max_thread_items
            ),
        ));
    }
    let limit = spec.thread_item_max.or(spec.text_max).unwrap_or(usize::MAX);
    check_thread_items(items, limit, spec, out);
}

fn check_thread_items(items: &[Json], limit: usize, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    for (index, item) in items.iter().enumerate() {
        let Some(text) = item.as_str() else {
            out.push(Violation::new(
                "invalid_thread_item",
                "copy.thread",
                format!("thread item {} must be a string", index + 1),
            ));
            continue;
        };
        if text_len(text) > limit {
            out.push(Violation::new(
                "thread_item_too_long",
                "copy.thread",
                format!(
                    "{} thread item {} is {} characters; limit is {limit}",
                    spec.name,
                    index + 1,
                    text_len(text)
                ),
            ));
        }
    }
}

fn validate_hashtags(copy: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let Some(tags) = copy.get("hashtags") else {
        return;
    };
    let Some(items) = tags.as_array() else {
        out.push(Violation::new(
            "invalid_hashtags",
            "copy.hashtags",
            "hashtags must be an array of strings",
        ));
        return;
    };
    if items.len() > spec.max_hashtags {
        out.push(Violation::new(
            "too_many_hashtags",
            "copy.hashtags",
            format!(
                "{} allows {} hashtags; got {}",
                spec.name,
                spec.max_hashtags,
                items.len()
            ),
        ));
    }
    for tag in items {
        check_hashtag(tag, out);
    }
}

fn check_hashtag(tag: &Json, out: &mut Vec<Violation>) {
    let Some(raw) = tag.as_str() else {
        out.push(Violation::new(
            "invalid_hashtag",
            "copy.hashtags",
            "each hashtag must be a string",
        ));
        return;
    };
    let name = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    let valid = !name.is_empty()
        && name.len() <= 100
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    if !valid {
        out.push(Violation::new(
            "invalid_hashtag",
            "copy.hashtags",
            format!("hashtag {raw} is malformed"),
        ));
    }
}

fn validate_chapters(copy: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let Some(chapters) = copy.get("chapters") else {
        return;
    };
    let Some(items) = chapters.as_array() else {
        out.push(Violation::new(
            "invalid_chapters",
            "copy.chapters",
            "chapters must be an array",
        ));
        return;
    };
    if items.len() > 50 {
        out.push(Violation::new(
            "too_many_chapters",
            "copy.chapters",
            "at most 50 chapters are allowed",
        ));
    }
    if spec.adapter == AdapterKind::YouTube && !items.is_empty() {
        let first = items[0].as_str().unwrap_or("").trim_start();
        if !first.starts_with("00:00") {
            out.push(Violation::new(
                "chapters_must_start_at_zero",
                "copy.chapters",
                "YouTube chapters must start with 00:00",
            ));
        }
    }
}

fn validate_privacy(copy: &Json, out: &mut Vec<Violation>) {
    if let Some(privacy) = copy.get("privacy")
        && !matches!(privacy, Json::Null)
        && !matches!(privacy.as_str(), Some("private" | "unlisted" | "public"))
    {
        out.push(Violation::new(
            "invalid_privacy",
            "copy.privacy",
            "privacy must be private, unlisted or public",
        ));
    }
}
