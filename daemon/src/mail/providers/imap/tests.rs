use super::config_from_payload;
use crate::json;

#[test]
fn protocol_errors_ignore_literal_bodies_and_catch_tagged_failures() {
    let body = b"* 1 FETCH (BODY[] {21}\r\n* NO fake body line\r\n)\r\nA001 OK done\r\n";
    assert!(super::protocol_error(body).is_none());
    let failed = b"* SEARCH\r\nA002 NO [NONEXISTENT] Invalid folder\r\n";
    let error = super::protocol_error(failed).expect("tagged NO");
    assert!(error.contains("NONEXISTENT"), "{error}");
    let untagged = b"* BAD invalid command\r\n";
    assert!(super::protocol_error(untagged).is_some());
}

#[test]
fn parses_list_responses_and_rejects_plaintext_without_opt_in() {
    let raw = b"* LIST (\\HasNoChildren \\Sent) \"/\" \"Sent\"\r\n* LIST () \".\" Archive\r\n";
    let folders = super::parse::parse_list_for_test(raw);
    assert_eq!(folders.len(), 2);
    assert_eq!(folders[0].role.as_deref(), Some("sent"));
    assert_eq!(folders[1].name, "Archive");
    assert_eq!(folders[1].role.as_deref(), Some("archive"));
    let body = json::parse(
        r#"{"email":"me@example.com","imap_host":"imap.example.com","imap_tls":false,"smtp_host":"smtp.example.com","smtp_tls":false,"password":"secret"}"#,
    )
    .unwrap();
    let error = config_from_payload(&body).expect_err("tls required");
    assert!(error.message.contains("TLS"));
    let loopback = json::parse(
        r#"{"email":"me@example.com","imap_host":"127.0.0.1","imap_tls":false,"smtp_host":"127.0.0.1","smtp_tls":false,"password":"secret"}"#,
    )
    .unwrap();
    assert!(config_from_payload(&loopback).is_ok());
}
