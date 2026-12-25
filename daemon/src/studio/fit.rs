//! Fit a base copy object to one platform's limits when deriving variants.
//! Truncation is by Unicode scalar value and deterministic; constraints are
//! still validated after fitting so nothing is hidden.

use crate::json::Json;
use crate::studio::platform::{Platform, PlatformSpec};

pub fn fit_copy(base: &Json, platform: Platform) -> Json {
    let spec = platform.spec();
    let mut copy = match base.as_object() {
        Some(_) => base.clone(),
        None => Json::object(vec![]),
    };
    fit_title(&mut copy, &spec);
    fit_body(&mut copy, &spec);
    fit_thread(&mut copy, &spec);
    fit_hashtags(&mut copy, &spec);
    fit_chapters(&mut copy, &spec);
    copy
}

fn truncate(value: &str, limit: usize) -> String {
    if limit == 0 {
        return String::new();
    }
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= limit {
        return value.to_string();
    }
    if limit == 1 {
        return "…".to_string();
    }
    let mut out: String = chars.into_iter().take(limit - 1).collect();
    out.push('…');
    out
}

fn fit_title(copy: &mut Json, spec: &PlatformSpec) {
    let Some(limit) = spec.title_max else {
        return;
    };
    let current = copy.get("title").and_then(Json::as_str).unwrap_or("");
    let title = if current.trim().is_empty() {
        "Untitled".to_string()
    } else {
        truncate(current.trim(), limit)
    };
    crate::studio::util::set(copy, "title", Json::string(title));
}

fn body_text(copy: &Json, spec: &PlatformSpec) -> String {
    let raw = if spec.adapter == crate::studio::platform::AdapterKind::Text {
        copy.get("text")
            .and_then(Json::as_str)
            .or_else(|| copy.get("description").and_then(Json::as_str))
            .unwrap_or("")
    } else {
        copy.get("description")
            .and_then(Json::as_str)
            .or_else(|| copy.get("text").and_then(Json::as_str))
            .unwrap_or("")
    };
    let limit = spec.text_max.unwrap_or(raw.chars().count());
    truncate(raw.trim(), limit)
}

fn fit_body(copy: &mut Json, spec: &PlatformSpec) {
    let fitted = body_text(copy, spec);
    if copy.get("description").is_some()
        || spec.adapter != crate::studio::platform::AdapterKind::Text
    {
        crate::studio::util::set(copy, "description", Json::string(&fitted));
    }
    if spec.adapter == crate::studio::platform::AdapterKind::Text {
        crate::studio::util::set(copy, "text", Json::string(&fitted));
    }
}

fn fit_thread(copy: &mut Json, spec: &PlatformSpec) {
    if spec.max_thread_items == 0 {
        crate::studio::util::remove(copy, "thread");
        return;
    }
    let limit = spec.thread_item_max.or(spec.text_max).unwrap_or(280);
    let existing: Vec<String> = copy
        .get("thread")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
        .map(|part| truncate(part.trim(), limit))
        .filter(|part| !part.is_empty())
        .take(spec.max_thread_items)
        .collect();
    let thread = if existing.is_empty() {
        let body = copy
            .get("text")
            .and_then(Json::as_str)
            .or_else(|| copy.get("description").and_then(Json::as_str))
            .unwrap_or("")
            .trim();
        if body.is_empty() {
            Vec::new()
        } else {
            vec![truncate(body, limit)]
        }
    } else {
        existing
    };
    if thread.is_empty() {
        crate::studio::util::remove(copy, "thread");
    } else {
        crate::studio::util::set(
            copy,
            "thread",
            Json::Array(thread.into_iter().map(Json::string).collect()),
        );
    }
}

fn fit_hashtags(copy: &mut Json, spec: &PlatformSpec) {
    let Some(tags) = copy.get("hashtags").and_then(Json::as_array) else {
        return;
    };
    let mut cleaned: Vec<Json> = Vec::new();
    for tag in tags {
        let Some(raw) = tag.as_str() else {
            continue;
        };
        let name = raw.trim().trim_start_matches('#');
        if name.is_empty()
            || name.len() > 100
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            continue;
        }
        let value = format!("#{name}");
        if !cleaned
            .iter()
            .any(|item| item.as_str() == Some(value.as_str()))
        {
            cleaned.push(Json::string(value));
        }
        if cleaned.len() >= spec.max_hashtags {
            break;
        }
    }
    crate::studio::util::set(copy, "hashtags", Json::Array(cleaned));
}

fn fit_chapters(copy: &mut Json, spec: &PlatformSpec) {
    let Some(chapters) = copy.get("chapters").and_then(Json::as_array) else {
        return;
    };
    let mut items: Vec<Json> = chapters
        .iter()
        .filter_map(Json::as_str)
        .map(|chapter| Json::string(chapter.trim()))
        .filter(|chapter| chapter.as_str().is_some_and(|text| !text.is_empty()))
        .take(50)
        .collect();
    if spec.adapter == crate::studio::platform::AdapterKind::YouTube && !items.is_empty() {
        let starts_at_zero = items[0]
            .as_str()
            .is_some_and(|text| text.trim_start().starts_with("00:00"));
        if !starts_at_zero {
            items.insert(0, Json::string("00:00 Intro"));
            items.truncate(50);
        }
    }
    crate::studio::util::set(copy, "chapters", Json::Array(items));
}
