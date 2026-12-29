#![allow(dead_code)]
//! Shared helpers for the mail route integration tests.

use std::path::Path;
use std::time::Duration;

use super::studio::{Harness, call};
use hutch_daemon::json::Json;
use hutch_daemon::provider::{CredentialStore, SystemCredentials};

pub const TEST_VAULT_KEY: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

pub fn test_credentials(app_data: &Path) -> SystemCredentials {
    SystemCredentials::file_store_with_master(app_data, TEST_VAULT_KEY).expect("vault")
}

pub fn field<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

pub fn gmail_app(secret: &str) -> Json {
    Json::object(vec![
        ("client_id", Json::string("client-abc12345")),
        ("client_secret", Json::string(secret)),
    ])
}

pub fn imap_payload(password: &str, port: u16) -> Json {
    Json::object(vec![
        ("email", Json::string("me@example.test")),
        ("imap_host", Json::string("127.0.0.1")),
        ("imap_port", Json::from(port)),
        ("imap_tls", Json::from(false)),
        ("smtp_host", Json::string("127.0.0.1")),
        ("smtp_port", Json::from(port)),
        ("smtp_tls", Json::from(false)),
        ("password", Json::string(password)),
    ])
}

pub fn decide(port: u16, approval_id: &str, decision: &str, key: &str) -> (u16, Json) {
    let body = Json::object(vec![("decision", Json::string(decision))]).to_string();
    let path = format!("/v1/approvals/{approval_id}/decision");
    let (status, raw) = call(
        port,
        "POST",
        &path,
        &[
            ("Idempotency-Key", key),
            ("Content-Type", "application/json"),
        ],
        Some(&body),
    );
    (
        status,
        hutch_daemon::json::parse(&raw).unwrap_or(Json::Null),
    )
}

pub fn wait_for(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    predicate()
}

pub fn all_capabilities(archive: bool, label: bool) -> Json {
    Json::object(vec![
        ("read", Json::from(true)),
        ("search", Json::from(true)),
        ("draft", Json::from(true)),
        ("send", Json::from(true)),
        ("archive", Json::from(archive)),
        ("label", Json::from(label)),
        ("folder", Json::from(true)),
        ("mark_read", Json::from(true)),
        ("undelete", Json::from(false)),
    ])
}

pub fn seed_imap_account(harness: &Harness, id: &str, capabilities: Json) {
    let reference = format!("keychain:hutch/mail/{id}/password");
    let smtp_reference = format!("keychain:hutch/mail/{id}/smtp");
    let credentials = test_credentials(&harness.app_data);
    credentials
        .mail_credential_store(&reference, "mailbox-secret-password")
        .expect("store password");
    let now = hutch_daemon::time::now_rfc3339();
    let account = Json::object(vec![
        ("id", Json::string(id)),
        ("provider", Json::string("imap_smtp")),
        ("email", Json::string("me@example.test")),
        ("display_name", Json::string("Test IMAP")),
        ("auth_kind", Json::string("password")),
        ("status", Json::string("connected")),
        ("is_default", Json::from(true)),
        ("scopes_granted", Json::Array(Vec::new())),
        ("capabilities", capabilities),
        ("folders", Json::Array(Vec::new())),
        ("labels", Json::Array(Vec::new())),
        ("last_checked_at", Json::string(&now)),
        ("last_error", Json::Null),
        ("credential_ref", Json::string(&reference)),
        ("smtp_credential_ref", Json::string(&smtp_reference)),
        ("imap_host", Json::string("127.0.0.1")),
        ("imap_port", Json::from(1u16)),
        ("imap_tls", Json::from(false)),
        ("imap_username", Json::string("me@example.test")),
        ("smtp_host", Json::string("127.0.0.1")),
        ("smtp_port", Json::from(1u16)),
        ("smtp_tls", Json::from(false)),
        ("smtp_username", Json::string("me@example.test")),
        ("from_address", Json::string("me@example.test")),
        ("created_at", Json::string(&now)),
        ("updated_at", Json::string(&now)),
    ]);
    let doc = Json::object(vec![
        ("version", Json::from(1)),
        ("accounts", Json::Array(vec![account])),
        ("default_account_id", Json::string(id)),
    ]);
    std::fs::create_dir_all(harness.app_data.join("mail")).expect("mail dir");
    std::fs::write(harness.app_data.join("mail/accounts.json"), doc.to_string()).expect("accounts");
}
