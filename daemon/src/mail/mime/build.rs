//! RFC 5322 message composition with a stable Message-ID and MIME attachments.

use std::sync::atomic::{AtomicU64, Ordering};

use super::super::encoding::{base64_encode, encode_header};
use super::super::types::OutgoingMessage;

static BOUNDARY_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Compose a UTF-8 message. `include_bcc` keeps the Bcc header for providers
/// (Gmail raw send) that route recipients from the message itself.
pub fn build_outgoing(message: &OutgoingMessage, include_bcc: bool) -> Vec<u8> {
    let mut out = header_block(message, include_bcc).into_bytes();
    let body = if message.attachments.is_empty() {
        text_part(message.body.as_bytes())
    } else {
        multipart_body(message)
    };
    out.extend_from_slice(body.as_bytes());
    out
}

fn header_block(message: &OutgoingMessage, include_bcc: bool) -> String {
    let mut headers = String::new();
    headers.push_str(&format!("From: {}\r\n", clean_header(&message.from)));
    push_addresses(&mut headers, "To", &message.to);
    if !message.cc.is_empty() {
        push_addresses(&mut headers, "Cc", &message.cc);
    }
    if include_bcc && !message.bcc.is_empty() {
        push_addresses(&mut headers, "Bcc", &message.bcc);
    }
    headers.push_str(&format!(
        "Subject: {}\r\n",
        encode_header(&clean_header(&message.subject))
    ));
    headers.push_str(&format!(
        "Date: {}\r\n",
        crate::channels::mime::rfc2822_now()
    ));
    headers.push_str(&format!(
        "Message-ID: <{}>\r\n",
        message.message_id.trim_matches(['<', '>'])
    ));
    if let Some(parent) = &message.in_reply_to {
        headers.push_str(&format!(
            "In-Reply-To: <{}>\r\n",
            parent.trim_matches(['<', '>'])
        ));
    }
    if !message.references.is_empty() {
        let refs = message
            .references
            .iter()
            .map(|id| format!("<{}>", id.trim_matches(['<', '>'])))
            .collect::<Vec<_>>()
            .join(" ");
        headers.push_str(&format!("References: {refs}\r\n"));
    }
    headers.push_str("MIME-Version: 1.0\r\n");
    headers
}

fn text_part(body: &[u8]) -> String {
    format!(
        "Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        base64_encode(body, true)
    )
}

fn multipart_body(message: &OutgoingMessage) -> String {
    let boundary = format!(
        "hutch-{}-{}",
        crate::time::unix_millis(),
        BOUNDARY_COUNTER.fetch_add(1, Ordering::SeqCst)
    );
    let mut out = format!("Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n");
    out.push_str(&format!("--{boundary}\r\n"));
    out.push_str(&text_part(message.body.as_bytes()));
    for attachment in &message.attachments {
        out.push_str(&format!("--{boundary}\r\n"));
        out.push_str(&attachment_part(attachment));
    }
    out.push_str(&format!("--{boundary}--\r\n"));
    out
}

fn attachment_part(attachment: &super::super::types::OutgoingAttachment) -> String {
    let name = super::super::util::sanitize_token(&attachment.name, "attachment");
    let mime = sanitize_mime(&attachment.content_type);
    format!(
        "Content-Type: {mime}; name=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\r\n{}\r\n",
        base64_encode(&attachment.data, true)
    )
}

fn push_addresses(headers: &mut String, name: &str, values: &[String]) {
    if values.is_empty() {
        return;
    }
    let line = values
        .iter()
        .map(|value| clean_header(value))
        .collect::<Vec<_>>()
        .join(", ");
    headers.push_str(&format!("{name}: {line}\r\n"));
}

fn clean_header(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !matches!(ch, '\r' | '\n' | '\0'))
        .collect::<String>()
        .trim()
        .to_string()
}

fn sanitize_mime(value: &str) -> String {
    let clean: String = value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '-' | '.' | '+'))
        .collect();
    if clean.contains('/') {
        clean
    } else {
        "application/octet-stream".to_string()
    }
}
