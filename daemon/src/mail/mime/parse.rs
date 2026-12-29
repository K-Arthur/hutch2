//! Bounded RFC 5322 header and multipart parsing for inbound mail.

use std::collections::BTreeMap;

use super::super::encoding::{decode_header, decode_text};
use super::super::types::AttachmentMeta;
use super::MAX_BODY_TEXT_BYTES;
use super::decode::{decode_transfer, html_to_text, truncate_text};

const MAX_PARTS: usize = 128;
const MAX_DEPTH: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct ParsedMessage {
    pub headers: Vec<(String, String)>,
    pub body_text: String,
    pub body_truncated: bool,
    pub attachments: Vec<AttachmentMeta>,
}

impl ParsedMessage {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn decoded(&self, name: &str) -> String {
        self.header(name).map(decode_header).unwrap_or_default()
    }

    pub fn address_list(&self, name: &str) -> Vec<String> {
        self.header(name)
            .map(|value| {
                split_addresses(&decode_header(value))
                    .into_iter()
                    .map(|(_, address)| address)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn references(&self) -> Vec<String> {
        self.header("references")
            .map(parse_message_ids)
            .unwrap_or_default()
    }
}

/// Parse one raw RFC 5322 message with bounded recursion and part count.
pub fn parse_message(raw: &[u8]) -> ParsedMessage {
    let raw = if raw.len() > super::MAX_MESSAGE_BYTES {
        &raw[..super::MAX_MESSAGE_BYTES]
    } else {
        raw
    };
    let (head, _) = split_message(raw);
    let headers = parse_headers(head);
    let mut out = ParsedMessage {
        headers,
        ..ParsedMessage::default()
    };
    let mut state = WalkState {
        budget: MAX_PARTS,
        text_parts: Vec::new(),
        html_parts: Vec::new(),
        attachments: Vec::new(),
    };
    walk(raw, 0, &mut state);
    let text = state.text_parts.into_iter().next().unwrap_or_else(|| {
        state
            .html_parts
            .into_iter()
            .next()
            .map(|html| html_to_text(&html))
            .unwrap_or_default()
    });
    let (body_text, truncated) = truncate_text(&text, MAX_BODY_TEXT_BYTES);
    out.body_text = body_text;
    out.body_truncated = truncated;
    out.attachments = state.attachments;
    out
}

struct WalkState {
    budget: usize,
    text_parts: Vec<String>,
    html_parts: Vec<String>,
    attachments: Vec<AttachmentMeta>,
}

fn walk(raw: &[u8], depth: usize, state: &mut WalkState) {
    if state.budget == 0 {
        return;
    }
    state.budget -= 1;
    if depth > MAX_DEPTH {
        return;
    }
    let (head, body) = split_message(raw);
    let headers = parse_headers(head);
    let (mime, params) = parse_header_params(header_value(&headers, "content-type"), "text/plain");
    let mime = mime.to_ascii_lowercase();
    if walk_multipart(&mime, &params, body, depth, state) {
        return;
    }
    if mime == "message/rfc822" {
        let decoded = decode_transfer(header_value(&headers, "content-transfer-encoding"), body);
        walk(&decoded, depth + 1, state);
        return;
    }
    walk_leaf(&mime, &params, &headers, body, state);
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> &'a str {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
        .unwrap_or("")
}

fn walk_multipart(
    mime: &str,
    params: &[(String, String)],
    body: &[u8],
    depth: usize,
    state: &mut WalkState,
) -> bool {
    if !mime.starts_with("multipart/") {
        return false;
    }
    if let Some(boundary) = param(params, "boundary") {
        for part in split_multipart(body, &boundary) {
            walk(part, depth + 1, state);
        }
    }
    true
}

fn walk_leaf(
    mime: &str,
    params: &[(String, String)],
    headers: &[(String, String)],
    body: &[u8],
    state: &mut WalkState,
) {
    let (disp_kind, disp_params) =
        parse_header_params(header_value(headers, "content-disposition"), "inline");
    let filename = param(&disp_params, "filename")
        .or_else(|| param(params, "name"))
        .map(|value| decode_header(&value))
        .filter(|value| !value.is_empty());
    if disp_kind.eq_ignore_ascii_case("attachment") || filename.is_some() {
        push_attachment(mime, filename, headers, body, state);
        return;
    }
    let decoded = decode_transfer(header_value(headers, "content-transfer-encoding"), body);
    let charset = param(params, "charset").unwrap_or_else(|| "utf-8".to_string());
    let text = decode_text(&decoded, &charset);
    if mime == "text/html" {
        state.html_parts.push(text);
    } else if mime == "text/plain" || mime.is_empty() {
        state.text_parts.push(text);
    }
}

fn push_attachment(
    mime: &str,
    filename: Option<String>,
    headers: &[(String, String)],
    body: &[u8],
    state: &mut WalkState,
) {
    let decoded = decode_transfer(header_value(headers, "content-transfer-encoding"), body);
    let name = filename.unwrap_or_else(|| "attachment".to_string());
    state.attachments.push(AttachmentMeta {
        id: format!("att-{}", state.attachments.len() + 1),
        name: super::super::util::sanitize_token(&name, "attachment"),
        content_type: if mime.is_empty() {
            "application/octet-stream".to_string()
        } else {
            mime.to_string()
        },
        size_bytes: decoded.len() as u64,
    });
}

/// Split addresses on commas outside quotes and angle brackets.
pub fn split_addresses(value: &str) -> Vec<(String, String)> {
    let parts = split_address_parts(value);
    parts
        .into_iter()
        .map(|item| address_pair(&item))
        .filter(|(_, address)| !address.is_empty())
        .collect()
}

fn split_address_parts(value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut angle = 0i32;
    for ch in value.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            '<' if !quoted => {
                angle += 1;
                current.push(ch);
            }
            '>' if !quoted => {
                angle = (angle - 1).max(0);
                current.push(ch);
            }
            ',' if !quoted && angle == 0 => {
                parts.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    parts
}

fn address_pair(item: &str) -> (String, String) {
    match (item.find('<'), item.rfind('>')) {
        (Some(start), Some(end)) if end > start => (
            item[..start].trim().trim_matches('"').to_string(),
            item[start + 1..end].trim().to_string(),
        ),
        _ => (String::new(), item.trim().to_string()),
    }
}

pub fn parse_message_ids(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for ch in value.chars() {
        match ch {
            '<' => current.clear(),
            '>' => {
                push_id(&mut out, &current);
                current.clear();
            }
            ch if ch.is_whitespace() && current.is_empty() => {}
            ch => current.push(ch),
        }
    }
    for token in current.split_whitespace() {
        push_id(&mut out, token);
    }
    out
}

fn push_id(out: &mut Vec<String>, value: &str) {
    let id = value.trim();
    if !id.is_empty() && !out.iter().any(|item| item == id) {
        out.push(id.to_string());
    }
}

pub fn parse_headers(head: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(head);
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        push_header_line(&mut fields, line);
    }
    fields
}

fn push_header_line(fields: &mut Vec<(String, String)>, line: &str) {
    if line.starts_with(' ') || line.starts_with('\t') {
        if let Some((_, value)) = fields.last_mut() {
            value.push(' ');
            value.push_str(line.trim());
        }
        return;
    }
    if let Some((name, value)) = line.split_once(':') {
        let name = name.trim();
        if !name.is_empty() {
            fields.push((name.to_string(), value.trim().to_string()));
        }
    }
}

pub fn header_map(headers: &[(String, String)]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (name, value) in headers {
        map.entry(name.to_ascii_lowercase())
            .or_insert_with(|| value.clone());
    }
    map
}

pub(super) fn split_message(raw: &[u8]) -> (&[u8], &[u8]) {
    if let Some(index) = find(raw, b"\r\n\r\n") {
        return (&raw[..index], &raw[index + 4..]);
    }
    if let Some(index) = find(raw, b"\n\n") {
        return (&raw[..index], &raw[index + 2..]);
    }
    (raw, &[])
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn parse_header_params(value: &str, default: &str) -> (String, Vec<(String, String)>) {
    let mut parts = value.split(';');
    let base = parts.next().unwrap_or(default).trim();
    let mime = if base.is_empty() { default } else { base };
    let params = parts
        .filter_map(|segment| segment.split_once('='))
        .map(|(key, value)| {
            (
                key.trim().to_ascii_lowercase(),
                value
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string(),
            )
        })
        .collect();
    (mime.to_string(), params)
}

fn param(params: &[(String, String)], name: &str) -> Option<String> {
    params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
        .filter(|value| !value.is_empty())
}

fn split_multipart<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let marker = format!("--{boundary}");
    let marker = marker.as_bytes();
    let mut parts = Vec::new();
    let mut start = None;
    let mut cursor = 0;
    while cursor + marker.len() <= body.len() {
        if &body[cursor..cursor + marker.len()] != marker {
            cursor += 1;
            continue;
        }
        let after = cursor + marker.len();
        if let Some(begin) = start {
            push_part(&mut parts, &body[begin..cursor]);
        }
        if body.get(after..after + 2) == Some(b"--") {
            start = None;
            break;
        }
        let mut begin = after;
        if body.get(begin) == Some(&b'\r') {
            begin += 1;
        }
        if body.get(begin) == Some(&b'\n') {
            begin += 1;
        }
        start = Some(begin);
        cursor = begin;
    }
    if let Some(begin) = start {
        push_part(&mut parts, &body[begin..]);
    }
    parts
}

fn push_part<'a>(parts: &mut Vec<&'a [u8]>, part: &'a [u8]) {
    let mut end = part.len();
    if end > 0 && part[end - 1] == b'\n' {
        end -= 1;
    }
    if end > 0 && part[end - 1] == b'\r' {
        end -= 1;
    }
    if end > 0 {
        parts.push(&part[..end]);
    }
}
