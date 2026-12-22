use super::{FrozenEntry, FrozenPrefix, KEEP_RECENT_EXCHANGES, MAX_TOOL_OUTPUT_BYTES};

const APPROVAL_MARKERS: &[&str] = &[
    "approval",
    "approval.requested",
    "approval.decided",
    "approval.expired",
    "approval.withdrawn",
    "policy.decision",
    "approval_id",
    "approval_state",
    "\"approval\"",
];

pub(super) struct Layout {
    pub head_end: usize,
    pub tail_start: usize,
    pub approval: Vec<bool>,
}

pub(super) struct Processed {
    pub messages: Vec<Json>,
    pub layout: Layout,
    pub frozen: FrozenPrefix,
}

use crate::json::Json;

/// Processes outbound history for one request while freezing already-sent
/// messages: a raw message whose SHA-256 still matches the previous entry
/// reuses its exact processed form, so provider prompt-cache prefixes stay
/// byte-identical across steps. New messages are still capped/collapsed by the
/// normal head/middle/tail rules, and approval messages stay pinned.
pub(super) fn process(messages: &[Json], previous: &[FrozenEntry]) -> Processed {
    let head_end = head_end(messages);
    let tail_start = tail_start(messages, head_end);
    let mut approval = approval_marks(messages);
    pin_partners(messages, &mut approval);
    let raw_hashes = raw_hashes(messages);
    let kept = common_prefix(&raw_hashes, previous);
    let mut out = Vec::with_capacity(messages.len());
    for (index, message) in messages.iter().enumerate() {
        if index < kept {
            out.push(previous[index].processed.clone());
            continue;
        }
        let role = message_role(message);
        let replacement = if approval[index] || index < head_end {
            message.clone()
        } else if index >= tail_start {
            cap_or_keep(message, role)
        } else if is_tool_role(role) {
            collapse_observation(message)
        } else {
            message.clone()
        };
        out.push(replacement);
    }
    let frozen = raw_hashes
        .into_iter()
        .zip(out.iter().cloned())
        .map(|(raw_sha256, processed)| FrozenEntry {
            raw_sha256,
            processed,
        })
        .collect();
    Processed {
        messages: out,
        layout: Layout {
            head_end,
            tail_start,
            approval,
        },
        frozen,
    }
}

fn raw_hashes(messages: &[Json]) -> Vec<String> {
    messages
        .iter()
        .map(|message| crate::sha256::sha256_hex(message.to_string().as_bytes()))
        .collect()
}

fn common_prefix(raw_hashes: &[String], previous: &[FrozenEntry]) -> usize {
    raw_hashes
        .iter()
        .zip(previous)
        .take_while(|(hash, entry)| **hash == entry.raw_sha256)
        .count()
}

fn head_end(messages: &[Json]) -> usize {
    let systems = messages
        .iter()
        .take_while(|message| message_role(message) == Some("system"))
        .count();
    if systems < messages.len() {
        systems + 1
    } else {
        systems
    }
}

fn tail_start(messages: &[Json], head_end: usize) -> usize {
    let assistants: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(index, message)| *index >= head_end && message_role(message) == Some("assistant"))
        .map(|(index, _)| index)
        .collect();
    if assistants.len() < KEEP_RECENT_EXCHANGES {
        return head_end;
    }
    let mut start = assistants[assistants.len() - KEEP_RECENT_EXCHANGES];
    while start > head_end && message_role(&messages[start - 1]) == Some("user") {
        start -= 1;
    }
    start
}

fn approval_marks(messages: &[Json]) -> Vec<bool> {
    messages
        .iter()
        .map(|message| {
            let text = message.to_string().to_ascii_lowercase();
            APPROVAL_MARKERS.iter().any(|marker| text.contains(marker))
        })
        .collect()
}

fn pin_partners(messages: &[Json], approval: &mut [bool]) {
    for _ in 0..2 {
        for index in 0..messages.len() {
            if !approval[index] {
                continue;
            }
            if message_role(&messages[index]) == Some("assistant") {
                let ids = tool_call_ids(&messages[index]);
                pin_matching_tools(messages, &ids, approval);
            } else if is_tool_role(message_role(&messages[index]))
                && let Some(id) = messages[index]
                    .get("tool_call_id")
                    .and_then(Json::as_str)
                    .map(str::to_string)
            {
                pin_matching_assistants(messages, &id, approval);
            }
        }
    }
}

fn pin_matching_tools(messages: &[Json], ids: &[String], approval: &mut [bool]) {
    if ids.is_empty() {
        return;
    }
    for (index, message) in messages.iter().enumerate() {
        if !is_tool_role(message_role(message)) {
            continue;
        }
        if let Some(id) = message.get("tool_call_id").and_then(Json::as_str)
            && ids.iter().any(|value| value == id)
        {
            approval[index] = true;
        }
    }
}

fn pin_matching_assistants(messages: &[Json], id: &str, approval: &mut [bool]) {
    for (index, message) in messages.iter().enumerate() {
        if message_role(message) != Some("assistant") {
            continue;
        }
        if tool_call_ids(message).iter().any(|value| value == id) {
            approval[index] = true;
        }
    }
}

fn tool_call_ids(message: &Json) -> Vec<String> {
    message
        .get("tool_calls")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Json::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn message_role(message: &Json) -> Option<&str> {
    message.get("role").and_then(Json::as_str)
}

fn is_tool_role(role: Option<&str>) -> bool {
    matches!(role, Some("tool") | Some("function"))
}

fn cap_or_keep(message: &Json, role: Option<&str>) -> Json {
    if is_tool_role(role) {
        cap_message(message)
    } else {
        message.clone()
    }
}

fn cap_message(message: &Json) -> Json {
    let text = content_text(message);
    if text.len() <= MAX_TOOL_OUTPUT_BYTES {
        return message.clone();
    }
    let mut cut = MAX_TOOL_OUTPUT_BYTES;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let marker = format!(
        "{}\n[truncated: kept={} of {} bytes]",
        &text[..cut],
        cut,
        text.len()
    );
    set_content(message, marker)
}

fn collapse_observation(message: &Json) -> Json {
    let text = content_text(message);
    let call_id = message
        .get("tool_call_id")
        .and_then(Json::as_str)
        .unwrap_or("unknown");
    let name = message.get("name").and_then(Json::as_str).unwrap_or("tool");
    let line = format!(
        "[observation collapsed: tool_call_id={} name={} outcome={} bytes={}]",
        call_id,
        name,
        outcome_word(&text),
        text.len()
    );
    set_content(message, line)
}

fn outcome_word(text: &str) -> &'static str {
    let lower = text.to_ascii_lowercase();
    let trimmed = lower.trim_start();
    if trimmed.starts_with("error")
        || lower.contains("\"is_error\":true")
        || lower.contains("exit code 1")
        || lower.contains("failed")
        || lower.contains("denied")
    {
        "error"
    } else {
        "ok"
    }
}

fn content_text(message: &Json) -> String {
    match message.get("content") {
        Some(Json::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn set_content(message: &Json, content: String) -> Json {
    let Json::Object(mut entries) = message.clone() else {
        return message.clone();
    };
    if let Some(entry) = entries.iter_mut().find(|(name, _)| name == "content") {
        entry.1 = Json::string(content);
    } else {
        entries.push(("content".to_string(), Json::string(content)));
    }
    Json::Object(entries)
}
