//! Provider catalogue, OAuth app storage and attempt lifecycle, and atomic
//! IMAP/SMTP validation over the real daemon routes.

#[path = "support/mod.rs"]
mod support;

#[path = "studio_support/mod.rs"]
mod studio;

#[path = "mail_support/mod.rs"]
mod mail_support;

use hutch_daemon::json::Json;
use hutch_daemon::provider::CredentialStore;
use mail_support::{field, gmail_app};
use studio::{Harness, delete_json, get_json, post_json, request};

#[test]
fn providers_catalog_is_complete_and_oauth_app_secret_is_masked() {
    let harness = Harness::new("mail-providers");
    let port = harness.port;
    assert_provider_catalog(port);

    let secret = "oauth-client-secret-value-123";
    let (status, masked) = request(
        port,
        "PUT",
        "/v1/mail/providers/gmail/app",
        &gmail_app(secret),
    );
    assert_eq!(status, 200, "{masked}");
    assert!(!masked.to_string().contains(secret));
    assert_eq!(masked.get("configured").and_then(Json::as_bool), Some(true));
    assert_eq!(
        masked.get("client_id_masked").and_then(Json::as_str),
        Some("clie…2345")
    );
    let credentials = mail_support::test_credentials(&harness.app_data);
    assert_eq!(
        credentials.mail_credential_present("keychain:hutch/mail/_app-google/app"),
        Ok(true)
    );
    let mail_listing = std::fs::read_dir(harness.app_data.join("mail"))
        .map(|read| read.flatten().count())
        .unwrap_or(0);
    assert_eq!(
        mail_listing, 0,
        "an OAuth app secret must not create mail account files"
    );
    let (status, removed) = delete_json(port, "/v1/mail/providers/gmail/app");
    assert_eq!(status, 200, "{removed}");
    assert_eq!(
        removed.get("configured").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        credentials.mail_credential_present("keychain:hutch/mail/_app-google/app"),
        Ok(false)
    );
    let (status, bad) = request(
        port,
        "PUT",
        "/v1/mail/providers/unknown/app",
        &gmail_app(secret),
    );
    assert_eq!(status, 400, "{bad}");
}

fn assert_provider_catalog(port: u16) {
    let (status, catalog) = get_json(port, "/v1/mail/providers");
    assert_eq!(status, 200, "{catalog}");
    let providers = catalog
        .get("providers")
        .and_then(Json::as_array)
        .expect("providers");
    let ids: Vec<&str> = providers
        .iter()
        .filter_map(|item| item.get("id").and_then(Json::as_str))
        .collect();
    assert_eq!(ids, vec!["gmail", "microsoft365", "imap_smtp"]);
    let gmail = providers
        .iter()
        .find(|item| field(item, "id") == "gmail")
        .unwrap();
    let scopes: Vec<&str> = gmail
        .get("scopes")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .filter_map(Json::as_str)
        .collect();
    assert!(scopes.iter().any(|scope| scope.ends_with("gmail.compose")));
    assert!(!scopes.iter().any(|scope| scope.ends_with("gmail.modify")));
    assert_eq!(gmail.get("configured").and_then(Json::as_bool), Some(false));
}

#[test]
fn oauth_attempt_uses_pkce_loopback_and_cancels_cleanly_without_secrets() {
    let harness = Harness::new("mail-oauth");
    let port = harness.port;
    let (account_id, attempt_id) = create_and_start_gmail_oauth(&harness, port);

    let (status, busy) = post_json(
        port,
        &format!("/v1/mail/accounts/{account_id}/oauth/start"),
        &Json::object(vec![]),
    );
    assert_eq!(status, 409, "{busy}");
    assert_eq!(field(&busy, "code"), "oauth_in_progress");
    let (_, pending) = get_json(port, &format!("/v1/mail/oauth/{attempt_id}"));
    assert_eq!(field(&pending, "status"), "pending");
    let (status, cancelled) = post_json(
        port,
        &format!("/v1/mail/oauth/{attempt_id}/cancel"),
        &Json::object(vec![]),
    );
    assert_eq!(status, 200, "{cancelled}");
    assert_eq!(field(&cancelled, "status"), "cancelled");

    let (status, modify) = post_json(
        port,
        &format!("/v1/mail/accounts/{account_id}/oauth/start"),
        &Json::object(vec![("include_modify", Json::from(true))]),
    );
    assert_eq!(status, 201, "{modify}");
    assert!(field(&modify, "authorize_url").contains("gmail.modify"));
    let second = field(&modify, "attempt_id").to_string();
    let _ = post_json(
        port,
        &format!("/v1/mail/oauth/{second}/cancel"),
        &Json::object(vec![]),
    );

    let (status, disconnected) = delete_json(port, &format!("/v1/mail/accounts/{account_id}"));
    assert_eq!(status, 200, "{disconnected}");
    assert_eq!(
        disconnected
            .get("credentials_removed")
            .and_then(Json::as_bool),
        Some(false)
    );
    let (_, list) = get_json(port, "/v1/mail/accounts");
    let accounts = list.get("accounts").and_then(Json::as_array).unwrap();
    assert_eq!(field(&accounts[0], "status"), "disconnected");
    assert_eq!(list.get("default_account_id"), Some(&Json::Null));
}

fn create_and_start_gmail_oauth(harness: &Harness, port: u16) -> (String, String) {
    let (status, created) = post_json(
        port,
        "/v1/mail/accounts",
        &Json::object(vec![
            ("provider", Json::string("gmail")),
            ("display_name", Json::string("Work")),
        ]),
    );
    assert_eq!(status, 201, "{created}");
    let account_id = field(&created, "id").to_string();
    assert_eq!(field(&created, "status"), "checking");
    assert!(field(&created, "credential_ref").starts_with("keychain:hutch/mail/"));
    let (status, missing) = post_json(
        port,
        &format!("/v1/mail/accounts/{account_id}/oauth/start"),
        &Json::object(vec![]),
    );
    assert_eq!(status, 409, "{missing}");
    assert_eq!(field(&missing, "code"), "oauth_app_missing");
    let (status, _) = request(
        port,
        "PUT",
        "/v1/mail/providers/gmail/app",
        &gmail_app("secret-2"),
    );
    assert_eq!(status, 200);
    let (status, started) = post_json(
        port,
        &format!("/v1/mail/accounts/{account_id}/oauth/start"),
        &Json::object(vec![]),
    );
    assert_eq!(status, 201, "{started}");
    let attempt_id = field(&started, "attempt_id").to_string();
    let authorize = field(&started, "authorize_url");
    assert!(authorize.contains("accounts.google.com"));
    assert!(authorize.contains("code_challenge_method=S256"));
    assert!(authorize.contains("state="));
    assert!(authorize.contains("gmail.compose") && !authorize.contains("gmail.modify"));
    assert!(field(&started, "redirect_uri").starts_with("http://127.0.0.1:"));
    assert!(field(&started, "redirect_uri").ends_with("/callback"));
    assert!(!started.to_string().contains("secret-2"));
    let _ = harness.app_data.join("mail");
    (account_id, attempt_id)
}

#[test]
fn imap_validation_is_atomic_and_reports_network_failure_without_secrets() {
    let harness = Harness::new("mail-imap");
    let port = harness.port;
    let password = "super-secret-mail-password";
    let body = mail_support::imap_payload(password, 1);
    let (status, failure) = post_json(port, "/v1/mail/accounts/imap/test", &body);
    assert_eq!(status, 502, "{failure}");
    assert!(!failure.to_string().contains(password));
    assert!(matches!(
        field(&failure, "code"),
        "imap_unreachable" | "mail_unreachable"
    ));
    let (status, save_failure) = post_json(port, "/v1/mail/accounts/imap", &body);
    assert_eq!(status, 502, "{save_failure}");
    let (_, accounts) = get_json(port, "/v1/mail/accounts");
    assert!(
        accounts
            .get("accounts")
            .and_then(Json::as_array)
            .unwrap()
            .is_empty()
    );
    let on_disk = std::fs::read_dir(harness.app_data.join("secrets"))
        .map(|read| {
            read.flatten()
                .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    assert!(
        !on_disk.contains(password),
        "a failed test must store no password"
    );
}

#[test]
fn imap_payload_validation_rejects_plaintext_without_opt_in_and_bad_email() {
    let harness = Harness::new("mail-imap-payload");
    let port = harness.port;
    let (status, refused) = post_json(
        port,
        "/v1/mail/accounts/imap/test",
        &Json::object(vec![
            ("email", Json::string("me@example.test")),
            ("imap_host", Json::string("imap.example.test")),
            ("imap_tls", Json::from(false)),
            ("smtp_host", Json::string("smtp.example.test")),
            ("smtp_tls", Json::from(false)),
            ("password", Json::string("pw")),
        ]),
    );
    assert_eq!(status, 400, "{refused}");
    assert!(field(&refused, "message").contains("TLS"));
    let (status, bad_email) = post_json(
        port,
        "/v1/mail/accounts/imap/test",
        &Json::object(vec![
            ("email", Json::string("not-an-address")),
            ("imap_host", Json::string("127.0.0.1")),
            ("smtp_host", Json::string("127.0.0.1")),
            ("password", Json::string("pw")),
        ]),
    );
    assert_eq!(status, 400, "{bad_email}");
    let (status, unknown) = post_json(
        port,
        "/v1/mail/accounts",
        &Json::object(vec![("provider", Json::string("imap_smtp"))]),
    );
    assert_eq!(status, 400, "{unknown}");
    assert_eq!(field(&unknown, "code"), "invalid_provider");
}
