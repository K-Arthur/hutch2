use std::sync::atomic::{AtomicU64, Ordering};

use super::mime::rfc2822_now;

static MESSAGE_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn compose_message(
    from: &str,
    to: &str,
    subject: &str,
    body: &str,
    in_reply_to: Option<&str>,
    references: &[String],
) -> String {
    let clean = |value: &str| {
        value
            .replace('\r', "\n")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let from = clean(from);
    let to = clean(to);
    let subject = clean(subject);
    let subject = if subject.to_ascii_lowercase().starts_with("re:") {
        subject
    } else if subject.is_empty() {
        "Re: Hutch".to_string()
    } else {
        format!("Re: {subject}")
    };
    let message_id = message_id(&from);
    let mut message = String::new();
    message.push_str(&format!("From: {from}\r\n"));
    message.push_str(&format!("To: {to}\r\n"));
    message.push_str(&format!("Subject: {subject}\r\n"));
    message.push_str(&format!("Date: {}\r\n", rfc2822_now()));
    message.push_str(&format!("Message-ID: {message_id}\r\n"));
    if let Some(parent) = in_reply_to {
        message.push_str(&format!("In-Reply-To: <{parent}>\r\n"));
    }
    if !references.is_empty() {
        let refs = references
            .iter()
            .map(|item| format!("<{item}>"))
            .collect::<Vec<_>>()
            .join(" ");
        message.push_str(&format!("References: {refs}\r\n"));
    }
    message.push_str("MIME-Version: 1.0\r\n");
    message.push_str("Content-Type: text/plain; charset=utf-8\r\n");
    message.push_str("Content-Transfer-Encoding: 8bit\r\n\r\n");
    message.push_str(body);
    message
}

fn message_id(from: &str) -> String {
    let domain = from
        .rsplit_once('@')
        .map(|(_, domain)| domain.trim_matches('>').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "hutch.local".to_string());
    format!(
        "<hutch-{}-{}@{domain}>",
        crate::time::unix_millis(),
        MESSAGE_COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

pub fn encode_folder(folder: &str) -> String {
    let mut out = String::new();
    for character in folder.chars() {
        match character {
            '%' => out.push_str("%25"),
            ' ' => out.push_str("%20"),
            ';' => out.push_str("%3B"),
            '?' => out.push_str("%3F"),
            '#' => out.push_str("%23"),
            '/' => out.push_str("%2F"),
            other => out.push(other),
        }
    }
    out
}

pub fn curl_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}
