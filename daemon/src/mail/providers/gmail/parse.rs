//! Gmail API JSON to Hutch mail views. Only headers, text bodies and
//! attachment metadata are decoded; attachment bodies are never fetched here.

use std::collections::BTreeMap;

use crate::json::Json;

use crate::mail::encoding::base64_decode;
use crate::mail::mime::{html_to_text, parse_message_ids, split_addresses};
use crate::mail::types::{AttachmentMeta, Folder, MessageView, SendAs, ThreadSummary, ThreadView};
use crate::mail::util;

const MAX_PARTS: usize = 128;
const MAX_DEPTH: usize = 8;

fn headers(msg: &Json) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let list = msg
        .get("payload")
        .and_then(|payload| payload.get("headers"))
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    for header in list {
        let name = header.get("name").and_then(Json::as_str).unwrap_or("");
        let value = header.get("value").and_then(Json::as_str).unwrap_or("");
        if !name.is_empty() {
            map.entry(name.to_ascii_lowercase())
                .or_insert_with(|| value.to_string());
        }
    }
    map
}

fn header_string(map: &BTreeMap<String, String>, name: &str) -> String {
    map.get(name)
        .map(|value| crate::mail::encoding::decode_header(value))
        .unwrap_or_default()
}

fn addresses(map: &BTreeMap<String, String>, name: &str) -> Vec<String> {
    map.get(name)
        .map(|value| {
            split_addresses(&crate::mail::encoding::decode_header(value))
                .into_iter()
                .map(|(_, address)| address)
                .collect()
        })
        .unwrap_or_default()
}

fn labels(msg: &Json) -> Vec<String> {
    util::arr_strings(msg, "labelIds")
}

fn date_of(msg: &Json, map: &BTreeMap<String, String>) -> Option<String> {
    if let Some(value) = msg.get("internalDate").and_then(Json::as_str)
        && let Ok(millis) = value.parse::<u64>()
    {
        return Some(crate::time::rfc3339_from_unix(millis / 1000));
    }
    map.get("date").cloned()
}

pub fn message_view(msg: &Json, fallback_thread: &str) -> MessageView {
    let map = headers(msg);
    let mut state = BodyState::default();
    if let Some(payload) = msg.get("payload") {
        walk_part(payload, 0, &mut state);
    }
    let body = state
        .text
        .or_else(|| state.html.map(|html| html_to_text(&html)))
        .unwrap_or_default();
    let (body_text, body_truncated) = truncate(&body, 128 * 1024);
    MessageView {
        id: util::str_field(msg, "id").to_string(),
        thread_id: util::opt_str(msg, "threadId").unwrap_or_else(|| fallback_thread.to_string()),
        from: header_string(&map, "from"),
        to: addresses(&map, "to"),
        cc: addresses(&map, "cc"),
        subject: header_string(&map, "subject"),
        date: date_of(msg, &map),
        snippet: util::str_field(msg, "snippet").to_string(),
        body_text,
        body_truncated,
        message_id: map.get("message-id").cloned(),
        in_reply_to: map.get("in-reply-to").map(|value| normalize_id(value)),
        references: map
            .get("references")
            .map(|value| parse_message_ids(value))
            .unwrap_or_default(),
        attachments: state.attachments,
        unread: labels(msg).iter().any(|label| label == "UNREAD"),
        labels: labels(msg),
        folder: None,
    }
}

fn normalize_id(value: &str) -> String {
    value
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim()
        .to_string()
}

fn truncate(text: &str, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text.to_string(), false);
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true)
}

#[derive(Default)]
struct BodyState {
    text: Option<String>,
    html: Option<String>,
    attachments: Vec<AttachmentMeta>,
    parts: usize,
}

fn walk_part(part: &Json, depth: usize, state: &mut BodyState) {
    if state.parts >= MAX_PARTS || depth > MAX_DEPTH {
        return;
    }
    state.parts += 1;
    let mime = util::str_field(part, "mimeType").to_ascii_lowercase();
    let filename = util::str_field(part, "filename").to_string();
    if !filename.is_empty() {
        let body = part.get("body");
        let size = body
            .and_then(|item| item.get("size"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let id = body
            .and_then(|item| item.get("attachmentId"))
            .and_then(Json::as_str)
            .or_else(|| part.get("partId").and_then(Json::as_str))
            .unwrap_or("")
            .to_string();
        state.attachments.push(AttachmentMeta {
            id: if id.is_empty() {
                format!("att-{}", state.attachments.len() + 1)
            } else {
                id
            },
            name: util::sanitize_token(&filename, "attachment"),
            content_type: if mime.is_empty() {
                "application/octet-stream".to_string()
            } else {
                mime.clone()
            },
            size_bytes: size,
        });
        return;
    }
    if let Some(parts) = part.get("parts").and_then(Json::as_array) {
        for child in parts {
            walk_part(child, depth + 1, state);
        }
        return;
    }
    if mime == "text/plain" || mime == "text/html" {
        let data = part
            .get("body")
            .and_then(|body| body.get("data"))
            .and_then(Json::as_str)
            .unwrap_or("");
        if let Ok(bytes) = base64_decode(data) {
            let text = String::from_utf8_lossy(&bytes).to_string();
            if mime == "text/plain" && state.text.is_none() {
                state.text = Some(text);
            } else if mime == "text/html" && state.html.is_none() {
                state.html = Some(text);
            }
        }
    }
}

pub fn thread_summary(thread: &Json) -> ThreadSummary {
    let messages = thread
        .get("messages")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    let mut subject = String::new();
    let mut from = String::new();
    let mut participants: Vec<String> = Vec::new();
    let mut all_labels: Vec<String> = Vec::new();
    let mut message_ids = Vec::new();
    let mut last_date: Option<String> = None;
    for msg in messages {
        let map = headers(msg);
        if subject.is_empty() {
            subject = header_string(&map, "subject");
        }
        let sender = header_string(&map, "from");
        if from.is_empty() {
            from = sender.clone();
        }
        let mut values = vec![sender];
        values.extend(addresses(&map, "to"));
        values.extend(addresses(&map, "cc"));
        extend_unique(&mut participants, values);
        for label in labels(msg) {
            if !all_labels.contains(&label) {
                all_labels.push(label);
            }
        }
        let id = util::str_field(msg, "id").to_string();
        if !id.is_empty() {
            message_ids.push(id);
        }
        if let Some(date) = date_of(msg, &map) {
            last_date = Some(date);
        }
    }
    let unread = all_labels.iter().any(|label| label == "UNREAD");
    let important = all_labels
        .iter()
        .any(|label| label == "IMPORTANT" || label == "STARRED");
    let folder = all_labels
        .iter()
        .find(|label| label.starts_with("CATEGORY_") || *label == "INBOX")
        .cloned();
    ThreadSummary {
        id: util::str_field(thread, "id").to_string(),
        subject,
        snippet: util::str_field(thread, "snippet").to_string(),
        from,
        participants,
        message_count: messages.len() as u32,
        message_ids,
        unread,
        important,
        labels: all_labels,
        folder,
        last_message_at: last_date,
    }
}

pub fn thread_view(thread: &Json, fallback_id: &str) -> ThreadView {
    let messages = thread
        .get("messages")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    let id = util::opt_str(thread, "id").unwrap_or_else(|| fallback_id.to_string());
    let views: Vec<MessageView> = messages.iter().map(|msg| message_view(msg, &id)).collect();
    let summary = thread_summary(thread);
    ThreadView {
        id,
        subject: summary.subject,
        participants: summary.participants,
        message_ids: summary.message_ids,
        labels: summary.labels,
        messages: views,
    }
}

fn extend_unique(target: &mut Vec<String>, values: Vec<String>) {
    for value in values {
        if !value.is_empty() && !target.contains(&value) {
            target.push(value);
        }
    }
}

pub fn parse_labels(doc: &Json) -> (Vec<Folder>, Vec<Folder>) {
    let mut folders = Vec::new();
    let mut labels = Vec::new();
    for item in doc.get("labels").and_then(Json::as_array).unwrap_or(&[]) {
        let id = util::str_field(item, "id").to_string();
        let name = util::str_field(item, "name").to_string();
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let kind = util::str_field(item, "type");
        let folder = Folder {
            role: if kind == "system" {
                Some(name.to_ascii_lowercase())
            } else {
                None
            },
            id,
            name,
        };
        if kind == "system" {
            folders.push(folder);
        } else {
            labels.push(folder);
        }
    }
    (folders, labels)
}

pub fn parse_send_as(doc: &Json, primary: &str) -> Vec<SendAs> {
    let mut out: Vec<SendAs> = doc
        .get("sendAs")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|item| {
            let email = util::str_field(item, "sendAsEmail").to_ascii_lowercase();
            if email.is_empty() {
                return None;
            }
            Some(SendAs {
                email,
                name: util::opt_str(item, "displayName"),
                default: item
                    .get("isDefault")
                    .and_then(Json::as_bool)
                    .unwrap_or(false),
                verified: item
                    .get("verificationStatus")
                    .and_then(Json::as_str)
                    .is_none_or(|value| value == "accepted"),
            })
        })
        .collect();
    if out.is_empty() && !primary.is_empty() {
        out.push(SendAs {
            email: primary.to_string(),
            name: None,
            default: true,
            verified: true,
        });
    }
    out
}

pub fn parse_profile_email(doc: &Json) -> Option<String> {
    doc.get("emailAddress")
        .and_then(Json::as_str)
        .map(str::to_ascii_lowercase)
}
