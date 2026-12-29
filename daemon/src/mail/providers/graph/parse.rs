//! Microsoft Graph message/folder JSON to Hutch mail views. Bodies are text
//! only; attachment content is never fetched for reading.

use crate::json::Json;

use crate::mail::mime::{html_to_text, parse_message_ids, split_addresses};
use crate::mail::types::{AttachmentMeta, Folder, MessageView, ThreadSummary, ThreadView};
use crate::mail::util;

fn address_of(value: &Json) -> Option<(String, String)> {
    let record = value.get("emailAddress")?;
    let address = record.get("address").and_then(Json::as_str).unwrap_or("");
    if address.is_empty() {
        return None;
    }
    let name = record.get("name").and_then(Json::as_str).unwrap_or("");
    Some((name.to_string(), address.to_string()))
}

fn format_address(name: &str, address: &str) -> String {
    if name.trim().is_empty() {
        address.to_string()
    } else {
        format!("{} <{}>", name.trim(), address)
    }
}

pub fn from_string(value: Option<&Json>) -> String {
    value
        .and_then(address_of)
        .map(|(name, address)| format_address(&name, &address))
        .unwrap_or_default()
}

pub fn recipient_list(value: &Json, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(address_of)
                .map(|(name, address)| format_address(&name, &address))
                .collect()
        })
        .unwrap_or_default()
}

fn bare_address(value: &str) -> String {
    split_addresses(value)
        .into_iter()
        .next()
        .map(|(_, address)| address)
        .unwrap_or_else(|| value.to_string())
}

fn header_map(msg: &Json) -> Vec<(String, String)> {
    msg.get("internetMessageHeaders")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = item.get("name").and_then(Json::as_str)?;
                    let value = item.get("value").and_then(Json::as_str)?;
                    Some((name.to_ascii_lowercase(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn header(headers: &[(String, String)], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

fn body_text(msg: &Json) -> (String, bool) {
    let body = msg.get("body");
    let content_type = body
        .and_then(|item| item.get("contentType"))
        .and_then(Json::as_str)
        .unwrap_or("text");
    let content = body
        .and_then(|item| item.get("content"))
        .and_then(Json::as_str)
        .or_else(|| msg.get("bodyPreview").and_then(Json::as_str))
        .unwrap_or("");
    let text = if content_type.eq_ignore_ascii_case("html") {
        html_to_text(content)
    } else {
        content.to_string()
    };
    let (text, truncated) = truncate(&text, 128 * 1024);
    (text, truncated)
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

pub fn attachments(msg: &Json) -> Vec<AttachmentMeta> {
    msg.get("attachments")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = util::opt_str(item, "id")?;
                    Some(AttachmentMeta {
                        name: util::opt_str(item, "name")
                            .unwrap_or_else(|| "attachment".to_string()),
                        content_type: util::opt_str(item, "contentType")
                            .unwrap_or_else(|| "application/octet-stream".to_string()),
                        size_bytes: item.get("size").and_then(Json::as_u64).unwrap_or(0),
                        id,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn message_view(msg: &Json, fallback_thread: &str) -> MessageView {
    let headers = header_map(msg);
    let (body_text_value, body_truncated) = body_text(msg);
    let message_id =
        header(&headers, "message-id").or_else(|| util::opt_str(msg, "internetMessageId"));
    let in_reply_to = header(&headers, "in-reply-to").map(|value| trim_id(&value));
    let references = header(&headers, "references")
        .map(|value| parse_message_ids(&value))
        .unwrap_or_default();
    let categories = util::arr_strings(msg, "categories");
    MessageView {
        id: util::str_field(msg, "id").to_string(),
        thread_id: util::opt_str(msg, "conversationId")
            .unwrap_or_else(|| fallback_thread.to_string()),
        from: from_string(msg.get("from")),
        to: recipient_list(msg, "toRecipients")
            .into_iter()
            .map(|value| bare_address(&value))
            .collect(),
        cc: recipient_list(msg, "ccRecipients")
            .into_iter()
            .map(|value| bare_address(&value))
            .collect(),
        subject: util::str_field(msg, "subject").to_string(),
        date: util::opt_str(msg, "receivedDateTime"),
        snippet: util::str_field(msg, "bodyPreview").to_string(),
        body_text: body_text_value,
        body_truncated,
        message_id,
        in_reply_to,
        references,
        attachments: attachments(msg),
        unread: !msg.get("isRead").and_then(Json::as_bool).unwrap_or(true),
        labels: categories,
        folder: util::opt_str(msg, "parentFolderId"),
    }
}

fn trim_id(value: &str) -> String {
    value
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim()
        .to_string()
}

pub fn thread_id_of(msg: &Json) -> String {
    util::opt_str(msg, "conversationId")
        .or_else(|| util::opt_str(msg, "id"))
        .unwrap_or_default()
}

pub fn thread_summary(thread_id: &str, messages: &[&Json]) -> ThreadSummary {
    let mut subject = String::new();
    let mut from = String::new();
    let mut participants: Vec<String> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let mut message_ids = Vec::new();
    let mut unread = false;
    let mut important = false;
    let mut last_date: Option<String> = None;
    for msg in messages {
        if subject.is_empty() {
            subject = util::str_field(msg, "subject").to_string();
        }
        let sender = from_string(msg.get("from"));
        if from.is_empty() {
            from = sender.clone();
        }
        let mut values = vec![sender];
        for key in ["toRecipients", "ccRecipients"] {
            values.extend(recipient_list(msg, key));
        }
        extend_unique(&mut participants, values);
        for label in util::arr_strings(msg, "categories") {
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
        if !msg.get("isRead").and_then(Json::as_bool).unwrap_or(true) {
            unread = true;
        }
        if msg.get("importance").and_then(Json::as_str) == Some("high") {
            important = true;
        }
        if let Some(id) = util::opt_str(msg, "id") {
            message_ids.push(id);
        }
        if let Some(date) = util::opt_str(msg, "receivedDateTime") {
            last_date = Some(date);
        }
    }
    let snippet = messages
        .last()
        .map(|msg| util::str_field(msg, "bodyPreview").to_string())
        .unwrap_or_default();
    ThreadSummary {
        id: thread_id.to_string(),
        subject,
        snippet,
        from,
        participants,
        message_ids,
        message_count: messages.len() as u32,
        unread,
        important,
        labels,
        folder: None,
        last_message_at: last_date,
    }
}

pub fn thread_view(thread_id: &str, views: Vec<MessageView>) -> ThreadView {
    let subject = views
        .first()
        .map(|message| message.subject.clone())
        .unwrap_or_default();
    let message_ids = views.iter().map(|message| message.id.clone()).collect();
    let mut participants = Vec::new();
    for message in &views {
        if !message.from.is_empty() && !participants.contains(&message.from) {
            participants.push(message.from.clone());
        }
        for address in message.to.iter().chain(message.cc.iter()) {
            if !participants.contains(address) {
                participants.push(address.clone());
            }
        }
    }
    let labels = views
        .iter()
        .flat_map(|message| message.labels.clone())
        .fold(Vec::new(), |mut list, label| {
            if !list.contains(&label) {
                list.push(label);
            }
            list
        });
    ThreadView {
        id: thread_id.to_string(),
        subject,
        participants,
        message_ids,
        labels,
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

pub fn parse_folders(doc: &Json) -> Vec<Folder> {
    doc.get("value")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|item| {
            let id = util::opt_str(item, "id")?;
            let name = util::opt_str(item, "displayName").unwrap_or_else(|| id.clone());
            let role = util::opt_str(item, "wellKnownName")
                .map(|value| value.to_ascii_lowercase())
                .or_else(|| {
                    let lower = name.to_ascii_lowercase();
                    if matches!(
                        lower.as_str(),
                        "inbox"
                            | "drafts"
                            | "sent items"
                            | "archive"
                            | "deleted items"
                            | "junk email"
                    ) {
                        Some(lower.replace(' ', "_"))
                    } else {
                        None
                    }
                });
            Some(Folder { id, name, role })
        })
        .collect()
}

pub fn parse_categories(doc: &Json) -> Vec<Folder> {
    doc.get("value")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|item| {
            let name = util::opt_str(item, "displayName")?;
            let id = util::opt_str(item, "id").unwrap_or_else(|| name.clone());
            Some(Folder {
                id,
                name,
                role: None,
            })
        })
        .collect()
}
