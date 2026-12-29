use super::*;
use crate::mail::types::{OutgoingAttachment, OutgoingMessage};

#[test]
fn parses_multipart_with_attachment_and_html_fallback() {
    let raw = b"From: A <a@example.com>\r\nSubject: =?utf-8?B?SGVsbG8=?=\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi <b>there</b></p>\r\n--b\r\nContent-Type: application/pdf; name=\"a.pdf\"\r\nContent-Disposition: attachment; filename=\"a.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0=\r\n--b--\r\n";
    let parsed = parse_message(raw);
    assert_eq!(parsed.decoded("subject"), "Hello");
    assert_eq!(parsed.body_text, "Hi there");
    assert_eq!(parsed.attachments.len(), 1);
    assert_eq!(parsed.attachments[0].name, "a.pdf");
    assert_eq!(parsed.attachments[0].content_type, "application/pdf");
}

#[test]
fn composes_headers_and_attachments_without_injection() {
    let message = OutgoingMessage {
        from: "me@example.com".to_string(),
        to: vec!["you@example.com".to_string()],
        cc: Vec::new(),
        bcc: vec!["hidden@example.com".to_string()],
        subject: "Résumé\r\nBcc: x".to_string(),
        body: "body".to_string(),
        attachments: vec![OutgoingAttachment {
            name: "a.bin".to_string(),
            content_type: "application/octet-stream".to_string(),
            data: vec![1, 2, 3],
        }],
        message_id: "id@hutch.local".to_string(),
        in_reply_to: Some("parent@example.com".to_string()),
        references: vec!["root@example.com".to_string()],
        reply_to_provider_id: None,
    };
    let raw = String::from_utf8(build_outgoing(&message, true)).expect("utf8");
    assert!(raw.contains("In-Reply-To: <parent@example.com>"));
    assert!(raw.contains("Bcc: hidden@example.com"));
    assert!(raw.contains("Content-Type: multipart/mixed"));
    assert!(!raw.contains("\r\nBcc: x"));
    let without_bcc = String::from_utf8(build_outgoing(&message, false)).expect("utf8");
    assert!(!without_bcc.contains("Bcc:"));
}

#[test]
fn header_address_and_id_parsing_is_bounded() {
    let (_, address) = split_addresses("Dana <dana@example.com>, bob@example.com")[0].clone();
    assert_eq!(address, "dana@example.com");
    assert_eq!(
        parse_message_ids("<a@x> <b@x>\n <a@x>"),
        vec!["a@x".to_string(), "b@x".to_string()]
    );
}
