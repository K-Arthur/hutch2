//! Word-timestamp to caption cue grouping for the `set_captions` edit op.

use crate::json::Json;
use crate::media::RouteError;
use crate::media::util::{bad_request, get, string_field, u64_field};

const MAX_WORDS: usize = 10_000;
const MAX_CUE_WORDS: usize = 7;
const MAX_CUE_MS: u64 = 2_400_000;
const MAX_CUE_CHARS: usize = 48;

pub fn words_to_cues(words: &Json) -> Result<Vec<Json>, RouteError> {
    let items = words
        .as_array()
        .ok_or_else(|| bad_request("invalid_operation", "words must be an array"))?;
    if items.len() > MAX_WORDS {
        return Err(bad_request("invalid_operation", "too many words"));
    }
    let mut parsed = Vec::new();
    for item in items {
        let text = string_field(item, "text", "word")?;
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let start_us = u64_field(item, "start_us", "word")?;
        let end_us = u64_field(item, "end_us", "word")?.max(start_us + 1);
        parsed.push((
            trimmed.chars().take(64).collect::<String>(),
            start_us,
            end_us,
        ));
    }
    parsed.sort_by_key(|(_, start, _)| *start);
    let mut cues = Vec::new();
    let mut current: Vec<(String, u64, u64)> = Vec::new();
    for word in parsed {
        let next_span = current
            .first()
            .map(|first| word.2.saturating_sub(first.1))
            .unwrap_or(0);
        let next_chars: usize = current
            .iter()
            .map(|item| item.0.chars().count() + 1)
            .sum::<usize>()
            + word.0.chars().count();
        if !current.is_empty()
            && (current.len() >= MAX_CUE_WORDS
                || next_span > MAX_CUE_MS
                || next_chars > MAX_CUE_CHARS)
        {
            cues.push(cue_from_words(&current));
            current.clear();
        }
        let ends_sentence = word.0.ends_with('.') || word.0.ends_with('!') || word.0.ends_with('?');
        current.push(word);
        if ends_sentence || current.len() >= MAX_CUE_WORDS {
            cues.push(cue_from_words(&current));
            current.clear();
        }
    }
    if !current.is_empty() {
        cues.push(cue_from_words(&current));
    }
    for (index, cue) in cues.iter_mut().enumerate() {
        let id = format!("cue_{}", index + 1);
        crate::media::util::set(cue, "id", Json::string(id));
    }
    Ok(cues)
}

fn cue_from_words(words: &[(String, u64, u64)]) -> Json {
    let start_us = words.first().map(|item| item.1).unwrap_or(0);
    let end_us = words.last().map(|item| item.2).unwrap_or(start_us + 1);
    let text = join_words(words.iter().map(|item| item.0.as_str()));
    Json::object(vec![
        ("id", Json::string("")),
        ("start_us", Json::from(start_us)),
        ("end_us", Json::from(end_us.max(start_us + 1))),
        ("text", Json::string(text)),
        (
            "words",
            Json::Array(
                words
                    .iter()
                    .map(|(text, start, end)| {
                        Json::object(vec![
                            ("text", Json::string(text)),
                            ("start_us", Json::from(*start)),
                            ("end_us", Json::from((*end).max(*start + 1))),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn join_words<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for raw in words {
        let word = raw.trim();
        if word.is_empty() {
            continue;
        }
        let punctuation = word
            .chars()
            .next()
            .is_some_and(|ch| matches!(ch, ',' | '.' | '!' | '?' | ';' | ':' | ')'));
        if out.is_empty() || punctuation {
            out.push_str(word);
        } else {
            out.push(' ');
            out.push_str(word);
        }
    }
    out
}

pub fn normalize_cues(cues: &Json) -> Result<Vec<Json>, RouteError> {
    let items = cues
        .as_array()
        .ok_or_else(|| bad_request("invalid_operation", "cues must be an array"))?;
    if items.len() > 1000 {
        return Err(bad_request("invalid_operation", "too many cues"));
    }
    let mut normalized = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let entries = item
            .as_object()
            .ok_or_else(|| bad_request("invalid_operation", "cue must be an object"))?;
        for (key, _) in entries {
            if !matches!(
                key.as_str(),
                "id" | "start_us" | "end_us" | "text" | "words"
            ) {
                return Err(bad_request(
                    "invalid_operation",
                    format!("cue has unknown field {key}"),
                ));
            }
        }
        let start = u64_field(item, "start_us", "cue")?;
        let end = u64_field(item, "end_us", "cue")?;
        let text = string_field(item, "text", "cue")?;
        let id = match optional_id(item)? {
            Some(id) => id,
            None => format!("cue_{}", index + 1),
        };
        let words = get(item, "words")
            .cloned()
            .unwrap_or(Json::Array(Vec::new()));
        normalized.push(Json::object(vec![
            ("id", Json::string(id)),
            ("start_us", Json::from(start)),
            ("end_us", Json::from(end)),
            ("text", Json::string(text)),
            (
                "words",
                if matches!(words, Json::Null) {
                    Json::Array(Vec::new())
                } else {
                    words
                },
            ),
        ]));
    }
    Ok(normalized)
}

fn optional_id(cue: &Json) -> Result<Option<String>, RouteError> {
    match get(cue, "id") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(bad_request("invalid_operation", "cue.id must be a string")),
    }
}
