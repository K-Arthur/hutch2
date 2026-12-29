//! IMAP search, header/full fetches and thread grouping. Every fetch is
//! bounded and message content is returned as untrusted text.

use crate::json::Json;

use super::super::super::mime::{self, ParsedMessage};
use super::super::super::service::MailService;
use super::super::super::types::{
    MailError, MailResult, MessageView, SearchPage, SearchQuery, ThreadSummary,
};
use super::super::super::util;
use super::ops::map_imap_error;
use super::{ImapConfig, escape_quoted, extract_literal, imap_command};

pub fn encode_uid_id(folder: &str, uid: u32) -> String {
    format!("{}:{}", util::url_encode(folder), uid)
}

pub fn decode_uid_id(id: &str) -> MailResult<(String, u32)> {
    let (folder, uid) = id
        .split_once(':')
        .ok_or_else(|| MailError::bad_request("an IMAP message id must be <folder>:<uid>"))?;
    let folder = crate::subscription::encoding::percent_decode(folder)
        .map_err(|_| MailError::bad_request("the IMAP folder in the message id is malformed"))?;
    let uid = uid
        .parse::<u32>()
        .map_err(|_| MailError::bad_request("the IMAP uid in the message id is malformed"))?;
    Ok((folder, uid))
}

pub(super) fn search_command(
    config: &ImapConfig,
    folder: &str,
    command: &str,
) -> MailResult<Vec<u8>> {
    imap_command(config, folder, command).map_err(|error| map_imap_error(error, "IMAP"))
}

pub(super) fn parse_search_uids(output: &[u8]) -> Vec<u32> {
    let text = String::from_utf8_lossy(output);
    let mut uids = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let rest = if let Some(rest) = trimmed.strip_prefix("* SEARCH") {
            rest
        } else if let Some((_, rest)) = trimmed.split_once(" SEARCH") {
            rest
        } else {
            continue;
        };
        for token in rest.split_whitespace() {
            if let Ok(uid) = token.parse::<u32>()
                && !uids.contains(&uid)
            {
                uids.push(uid);
            }
        }
    }
    uids.sort_unstable();
    uids
}

fn parse_flags(output: &[u8]) -> (bool, bool) {
    let text = String::from_utf8_lossy(&output[..output.len().min(2048)]);
    let upper = text.to_ascii_uppercase();
    let mut seen = false;
    let mut flagged = false;
    if let Some(index) = upper.find("FLAGS") {
        let rest = &upper[index..];
        if let Some(open) = rest.find('(')
            && let Some(close) = rest[open..].find(')')
        {
            let flags = &rest[open + 1..open + close];
            seen = flags.contains("\\SEEN");
            flagged = flags.contains("\\FLAGGED");
        }
    }
    (seen, flagged)
}

struct Header {
    uid: u32,
    parsed: ParsedMessage,
    seen: bool,
    flagged: bool,
}

fn fetch_header(config: &ImapConfig, folder: &str, uid: u32) -> MailResult<Header> {
    let command = format!(
        "UID FETCH {uid} (FLAGS BODY.PEEK[HEADER.FIELDS (FROM TO CC SUBJECT DATE MESSAGE-ID IN-REPLY-TO REFERENCES)])"
    );
    let output = search_command(config, folder, &command)?;
    let bytes = extract_literal(&output).ok_or_else(|| {
        MailError::new(
            502,
            "imap_fetch_failed",
            "the IMAP header fetch returned no literal",
        )
    })?;
    let (seen, flagged) = parse_flags(&output);
    let headers = mime::parse_headers(&bytes[..bytes.len().min(1024 * 1024)]);
    Ok(Header {
        uid,
        parsed: ParsedMessage {
            headers,
            ..ParsedMessage::default()
        },
        seen,
        flagged,
    })
}

pub(super) fn fetch_full(
    config: &ImapConfig,
    folder: &str,
    uid: u32,
) -> MailResult<(ParsedMessage, bool)> {
    let fetch_bytes = mime::MAX_MESSAGE_BYTES + 1;
    let command = format!("UID FETCH {uid} (FLAGS BODY.PEEK[]<0.{fetch_bytes}>)");
    let output = search_command(config, folder, &command)?;
    let bytes = extract_literal(&output).ok_or_else(|| {
        MailError::new(
            502,
            "imap_fetch_failed",
            "the IMAP message fetch returned no literal",
        )
    })?;
    if bytes.len() > mime::MAX_MESSAGE_BYTES {
        return Err(MailError::new(
            413,
            "message_too_large",
            "the IMAP message exceeds the 10 MiB read limit",
        ));
    }
    let (seen, _) = parse_flags(&output);
    let parsed = mime::parse_message(&bytes);
    Ok((parsed, seen))
}

fn thread_root(header: &Header) -> String {
    let references = header.parsed.references();
    if let Some(root) = references.first() {
        return root.clone();
    }
    if let Some(parent) = header.parsed.header("in-reply-to") {
        let ids = mime::parse_message_ids(parent);
        if let Some(root) = ids.first() {
            return root.clone();
        }
    }
    for name in ["message-id", "message_id"] {
        if let Some(id) = header.parsed.header(name) {
            let trimmed = id.trim().trim_matches(['<', '>']).trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if let Some(id) = header.parsed.header(name.replace('_', "-").as_str()) {
            let trimmed = id.trim().trim_matches(['<', '>']).trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    format!("imap-uid-{}", header.uid)
}

pub(super) fn message_view(
    folder: &str,
    uid: u32,
    parsed: &ParsedMessage,
    seen: bool,
    body: Option<String>,
) -> MessageView {
    let message_id = parsed
        .header("message-id")
        .map(|value| value.trim().trim_matches(['<', '>']).to_string());
    let in_reply_to = parsed
        .header("in-reply-to")
        .and_then(|value| mime::parse_message_ids(value).into_iter().next());
    let references = parsed.references();
    let body_text = body.unwrap_or_default();
    MessageView {
        id: encode_uid_id(folder, uid),
        thread_id: String::new(),
        from: parsed.decoded("from"),
        to: parsed.address_list("to"),
        cc: parsed.address_list("cc"),
        subject: parsed.decoded("subject"),
        date: parsed.header("date").map(str::to_string),
        snippet: body_text.chars().take(160).collect(),
        body_text,
        body_truncated: false,
        message_id,
        in_reply_to,
        references,
        attachments: parsed.attachments.clone(),
        unread: !seen,
        labels: Vec::new(),
        folder: Some(folder.to_string()),
    }
}

fn search_criteria(config: &ImapConfig, query: &SearchQuery) -> MailResult<String> {
    if query
        .label
        .as_deref()
        .is_some_and(|label| !label.is_empty())
    {
        return Err(MailError::conflict(
            "capability_unsupported",
            "IMAP accounts have folders, not labels; use the folder filter or a move action",
        ));
    }
    let mut criteria: Vec<String> = Vec::new();
    if query.unread {
        criteria.push("UNSEEN".to_string());
    }
    if query.important {
        criteria.push("FLAGGED".to_string());
    }
    let text = query.query.trim();
    if !text.is_empty() {
        if text.chars().any(|ch| ch.is_control()) {
            return Err(MailError::bad_request(
                "search text contains a control character",
            ));
        }
        criteria.push(format!("TEXT \"{}\"", escape_quoted(text)));
    }
    if !text.is_ascii() {
        criteria.insert(0, "CHARSET UTF-8".to_string());
    }
    let _ = config;
    if criteria.is_empty() {
        Ok("ALL".to_string())
    } else {
        Ok(criteria.join(" "))
    }
}

pub fn search(
    service: &MailService,
    account: &Json,
    query: &SearchQuery,
) -> MailResult<SearchPage> {
    let config = super::config_from_account(service, account)?;
    let folder = query
        .folder
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "INBOX".to_string());
    let criteria = search_criteria(&config, query)?;
    let output = search_command(&config, &folder, &format!("UID SEARCH {criteria}"))?;
    let mut uids = parse_search_uids(&output);
    let before = page_before(query.page_token.as_deref())?;
    if let Some(limit) = before {
        uids.retain(|uid| *uid < limit);
    }
    let limit = query.limit.clamp(1, 25) as usize;
    let selected: Vec<u32> = if uids.len() > limit {
        uids[uids.len() - limit..].to_vec()
    } else {
        uids.clone()
    };
    let next = selected
        .first()
        .filter(|first| uids.iter().any(|uid| uid < *first))
        .map(|first| format!("before:{first}"));
    let mut headers = Vec::new();
    for uid in selected.iter().rev() {
        headers.push(fetch_header(&config, &folder, *uid)?);
    }
    let mut order: Vec<String> = Vec::new();
    let mut grouped: std::collections::HashMap<String, Vec<&Header>> =
        std::collections::HashMap::new();
    for header in &headers {
        let root = thread_root(header);
        if !grouped.contains_key(&root) {
            order.push(root.clone());
        }
        grouped.entry(root).or_default().push(header);
    }
    let mut threads = Vec::new();
    for root in order {
        if let Some(items) = grouped.get(&root) {
            threads.push(summarize(&folder, &root, items));
        }
    }
    Ok(SearchPage {
        threads,
        next_page_token: next,
    })
}

fn page_before(token: Option<&str>) -> MailResult<Option<u32>> {
    let Some(token) = token.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let rest = token
        .strip_prefix("before:")
        .ok_or_else(|| MailError::bad_request("invalid IMAP page token"))?;
    rest.parse::<u32>()
        .map(Some)
        .map_err(|_| MailError::bad_request("invalid IMAP page token"))
}

fn summarize(folder: &str, root: &str, items: &[&Header]) -> ThreadSummary {
    let first = items.first();
    let subject = first
        .map(|item| item.parsed.decoded("subject"))
        .unwrap_or_default();
    let from = first
        .map(|item| item.parsed.decoded("from"))
        .unwrap_or_default();
    let mut participants: Vec<String> = Vec::new();
    let mut message_ids = Vec::new();
    let mut unread = false;
    let mut important = false;
    for item in items {
        if !item.seen {
            unread = true;
        }
        if item.flagged {
            important = true;
        }
        for value in item
            .parsed
            .address_list("to")
            .into_iter()
            .chain(item.parsed.address_list("cc"))
        {
            if !participants.contains(&value) {
                participants.push(value);
            }
        }
        message_ids.push(encode_uid_id(folder, item.uid));
    }
    ThreadSummary {
        id: root.to_string(),
        subject,
        snippet: String::new(),
        from,
        participants,
        message_ids,
        message_count: items.len() as u32,
        unread,
        important,
        labels: Vec::new(),
        folder: Some(folder.to_string()),
        last_message_at: first.and_then(|item| item.parsed.header("date").map(str::to_string)),
    }
}

pub(super) fn flags_for(config: &ImapConfig, folder: &str, uid: u32) -> MailResult<(bool, bool)> {
    let command = format!("UID FETCH {uid} (FLAGS)");
    let output = search_command(config, folder, &command)?;
    Ok(parse_flags(&output))
}

pub(super) fn find_uids_by_message_id(
    config: &ImapConfig,
    folder: &str,
    message_id: &str,
) -> MailResult<Vec<u32>> {
    let bare = message_id.trim_matches(['<', '>']);
    let quoted = format!("<{}>", escape_quoted(bare));
    let command = format!("UID SEARCH HEADER \"Message-ID\" \"{quoted}\"");
    let output = search_command(config, folder, &command)?;
    Ok(parse_search_uids(&output))
}
