mod auth_support;

use std::collections::HashMap;

use auth_support::{TestServer, cookie_jar, headers_with_cookie, json_headers};
use serde_json::{Value, json};

const PASSWORD: &str = "correct-horse-battery-42";

fn header(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    json_headers(&HashMap::new(), extra)
}

fn signup(server: &TestServer, email: &str) -> u16 {
    let (response, _) = server.json(
        "POST",
        "/v1/auth/signup",
        &header(&[]),
        Some(&json!({"email": email, "password": PASSWORD})),
    );
    response.status
}

fn signin(
    server: &TestServer,
    email: &str,
    password: &str,
) -> (u16, Value, HashMap<String, String>) {
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &header(&[]),
        Some(&json!({"email": email, "password": password})),
    );
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    (response.status, value, jar)
}

fn signed_in(server: &TestServer, email: &str) -> (Value, HashMap<String, String>) {
    assert_eq!(signup(server, email), 202);
    let (status, value, jar) = signin(server, email, PASSWORD);
    assert_eq!(status, 200, "{value}");
    (value, jar)
}

fn authed(jar: &HashMap<String, String>, csrf: &str) -> Vec<(String, String)> {
    json_headers(jar, &[("X-CSRF-Token", csrf)])
}

fn reauth(server: &TestServer, jar: &HashMap<String, String>, csrf: &str) {
    let response = server.json(
        "POST",
        "/v1/auth/reauth",
        &authed(jar, csrf),
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(response.0.status, 200, "{}", response.1);
}

#[test]
fn email_change_requires_reauth_and_revokes_sessions_after_confirm() {
    let server = TestServer::start("email-change", |_, _| {});
    let (value, jar) = signed_in(&server, "old@example.com");
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    let headers = authed(&jar, &csrf);
    let denied = server.json(
        "POST",
        "/v1/auth/email/change",
        &headers,
        Some(&json!({"new_email": "new@example.com"})),
    );
    assert_eq!(denied.0.status, 403);
    assert_eq!(denied.1["error"]["code"], "reauth_required");
    reauth(&server, &jar, &csrf);
    let requested = server.json(
        "POST",
        "/v1/auth/email/change",
        &headers,
        Some(&json!({"new_email": "new@example.com"})),
    );
    assert_eq!(requested.0.status, 202, "{}", requested.1);
    assert!(server.mail_text().contains("/verify-email?token="));
    let token = server.mail_token("/verify-email?");
    let (still_old, value, _) = signin(&server, "old@example.com", PASSWORD);
    assert_eq!(still_old, 200, "{value}");
    let confirmed = server.json(
        "POST",
        "/v1/auth/email/change/confirm",
        &header(&[]),
        Some(&json!({"token": token})),
    );
    assert_eq!(confirmed.0.status, 200, "{}", confirmed.1);
    assert_eq!(confirmed.1["email"], "new@example.com");
    let old_session = server.json("GET", "/v1/auth/sessions", &json_headers(&jar, &[]), None);
    assert_eq!(old_session.0.status, 401);
    let (old_login, _, _) = signin(&server, "old@example.com", PASSWORD);
    assert_eq!(old_login, 401);
    let (new_login, value, _) = signin(&server, "new@example.com", PASSWORD);
    assert_eq!(new_login, 200, "{value}");
    let replay = server.json(
        "POST",
        "/v1/auth/email/change/confirm",
        &header(&[]),
        Some(&json!({"token": token})),
    );
    assert_eq!(replay.0.status, 400);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn email_change_rejects_taken_and_unchanged_addresses() {
    let server = TestServer::start("email-taken", |_, _| {});
    let _ = signed_in(&server, "taken-other@example.com");
    let (value, jar) = signed_in(&server, "owner-mail@example.com");
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    reauth(&server, &jar, &csrf);
    let headers = authed(&jar, &csrf);
    let taken = server.json(
        "POST",
        "/v1/auth/email/change",
        &headers,
        Some(&json!({"new_email": "taken-other@example.com"})),
    );
    assert_eq!(taken.0.status, 409, "{}", taken.1);
    assert_eq!(taken.1["error"]["code"], "email_taken");
    let same = server.json(
        "POST",
        "/v1/auth/email/change",
        &headers,
        Some(&json!({"new_email": "owner-mail@example.com"})),
    );
    assert_eq!(same.0.status, 400, "{}", same.1);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn email_change_tokens_expire_and_new_requests_supersede_them() {
    let server = TestServer::start("email-expiry", |_, _| {});
    let (value, jar) = signed_in(&server, "first@example.com");
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    reauth(&server, &jar, &csrf);
    let headers = authed(&jar, &csrf);
    let _ = server.json(
        "POST",
        "/v1/auth/email/change",
        &headers,
        Some(&json!({"new_email": "second@example.com"})),
    );
    let old_token = server.mail_token("/verify-email?");
    let _ = server.json(
        "POST",
        "/v1/auth/email/change",
        &headers,
        Some(&json!({"new_email": "third@example.com"})),
    );
    let fresh = server.mail_token("/verify-email?");
    assert_ne!(fresh, old_token);
    let superseded = server.json(
        "POST",
        "/v1/auth/email/change/confirm",
        &header(&[]),
        Some(&json!({"token": old_token})),
    );
    assert_eq!(superseded.0.status, 400);
    server.advance(24 * 3600 + 1);
    let expired = server.json(
        "POST",
        "/v1/auth/email/change/confirm",
        &header(&[]),
        Some(&json!({"token": fresh})),
    );
    assert_eq!(expired.0.status, 400);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn account_deletion_requires_confirmation_and_erases_identity() {
    let server = TestServer::start("delete-account", |_, _| {});
    let (value, jar) = signed_in(&server, "delete-me@example.com");
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    reauth(&server, &jar, &csrf);
    let headers = authed(&jar, &csrf);
    let wrong = server.json(
        "POST",
        "/v1/auth/account/delete",
        &headers,
        Some(&json!({"password": PASSWORD, "confirm": "wrong@example.com"})),
    );
    assert_eq!(wrong.0.status, 400, "{}", wrong.1);
    let bad_password = server.json(
        "POST",
        "/v1/auth/account/delete",
        &headers,
        Some(&json!({"password": "wrong-password-123", "confirm": "delete-me@example.com"})),
    );
    assert_eq!(bad_password.0.status, 401, "{}", bad_password.1);
    let deleted = server.json(
        "POST",
        "/v1/auth/account/delete",
        &headers,
        Some(&json!({"password": PASSWORD, "confirm": "delete-me@example.com"})),
    );
    assert_eq!(deleted.0.status, 200, "{}", deleted.1);
    let stale = server.json("GET", "/v1/auth/sessions", &json_headers(&jar, &[]), None);
    assert_eq!(stale.0.status, 401);
    let (login, _, _) = signin(&server, "delete-me@example.com", PASSWORD);
    assert_eq!(login, 401);
    let stored = std::fs::read_to_string(&server.data_file).expect("store");
    assert!(!stored.contains("delete-me@example.com"));
    assert!(stored.contains("account_erased"));
    assert_eq!(signup(&server, "delete-me@example.com"), 202);
    let (again, value, _) = signin(&server, "delete-me@example.com", PASSWORD);
    assert_eq!(again, 200, "{value}");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn devices_are_listed_and_removed_only_after_reauth() {
    let server = TestServer::start("devices", |_, _| {});
    let (value, jar) = signed_in(&server, "devices@example.com");
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    let account_id = value["account_id"].as_str().expect("id").to_string();
    let headers = authed(&jar, &csrf);
    reauth(&server, &jar, &csrf);
    let rotated = server.json("POST", "/v1/auth/account-token/rotate", &headers, None);
    let token = rotated.1["account_token"].as_str().expect("token");
    let bearer = header(&[("Authorization", &format!("Bearer {token}"))]);
    let registered = server.json(
        "POST",
        &format!("/v1/accounts/{account_id}/devices"),
        &bearer,
        Some(&json!({"kind": "desktop", "device_id": "dev-1", "name": "Studio Mac"})),
    );
    assert_eq!(registered.0.status, 200, "{}", registered.1);
    let list = server.json("GET", "/v1/auth/devices", &json_headers(&jar, &[]), None);
    assert_eq!(list.0.status, 200, "{}", list.1);
    assert_eq!(list.1["devices"][0]["device_id"], "dev-1");
    server.advance(301);
    let denied = server.json("DELETE", "/v1/auth/devices/dev-1", &headers, None);
    assert_eq!(denied.0.status, 403);
    reauth(&server, &jar, &csrf);
    let removed = server.json("DELETE", "/v1/auth/devices/dev-1", &headers, None);
    assert_eq!(removed.0.status, 200, "{}", removed.1);
    assert_eq!(removed.1["removed"], true);
    let list = server.json("GET", "/v1/auth/devices", &json_headers(&jar, &[]), None);
    assert_eq!(list.1["devices"].as_array().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn audit_trail_records_security_events_without_secrets() {
    let server = TestServer::start("audit", |_, _| {});
    let (value, jar) = signed_in(&server, "audit@example.com");
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    reauth(&server, &jar, &csrf);
    let audit = server.json("GET", "/v1/auth/audit", &json_headers(&jar, &[]), None);
    assert_eq!(audit.0.status, 200, "{}", audit.1);
    let events = audit.1["events"].as_array().expect("events");
    let names: Vec<&str> = events
        .iter()
        .filter_map(|event| event["event"].as_str())
        .collect();
    assert!(names.contains(&"signup"));
    assert!(names.contains(&"signin"));
    assert!(names.contains(&"reauth"));
    let text = audit.1.to_string();
    assert!(!text.contains(PASSWORD));
    assert!(!text.contains(&csrf));
    assert!(!text.contains(jar.get("hutch_session").unwrap()));
    assert!(!text.contains(jar.get("hutch_refresh").unwrap()));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn account_page_exposes_session_security_controls_and_audit() {
    let server = TestServer::start("account-ui", |_, _| {});
    let (_, jar) = signed_in(&server, "ui@example.com");
    let page = server.call("GET", "/account", &headers_with_cookie(&jar, &[]), "");
    assert_eq!(page.status, 200);
    for marker in [
        "data-account-page",
        "data-sessions",
        "data-devices",
        "data-audit",
        "data-mfa-card",
        "data-password-card",
        "data-email-card",
        "data-delete-card",
        "data-reauth-card",
        "This session",
    ] {
        assert!(page.body.contains(marker), "missing {marker}");
    }
    assert!(!page.body.contains("hat_"));
    assert!(!page.body.contains("hutch_session="));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn expired_access_refreshes_on_account_page_and_expired_refresh_redirects() {
    let server = TestServer::start("web-expiry", |_, _| {});
    let (_, mut jar) = signed_in(&server, "expiry-web@example.com");
    server.advance(901);
    let page = server.call("GET", "/account", &headers_with_cookie(&jar, &[]), "");
    assert_eq!(
        page.status, 200,
        "expired access should refresh from cookie"
    );
    assert!(
        page.set_cookies
            .iter()
            .any(|c| c.starts_with("hutch_session="))
    );
    cookie_jar(&page, &mut jar);
    server.advance(15 * 24 * 3600);
    let expired = server.call("GET", "/account", &headers_with_cookie(&jar, &[]), "");
    assert_eq!(expired.status, 303);
    assert_eq!(expired.header("location"), Some("/signin?expired=1"));
    let _ = std::fs::remove_dir_all(&server.dir);
}
