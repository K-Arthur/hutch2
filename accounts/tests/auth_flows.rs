mod auth_support;

use std::collections::HashMap;

use auth_support::{TestServer, cookie_jar, headers_with_cookie, json_headers};
use serde_json::{Value, json};

const PASSWORD: &str = "correct-horse-battery-42";
const NEW_PASSWORD: &str = "new-password-value-42";

fn header(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    json_headers(&HashMap::new(), extra)
}

fn signup(server: &TestServer, email: &str, password: &str) -> (u16, Value) {
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signup",
        &header(&[]),
        Some(&json!({"email": email, "password": password})),
    );
    (response.status, value)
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
    let (status, _) = signup(server, email, PASSWORD);
    assert_eq!(status, 202);
    let (status, value, jar) = signin(server, email, PASSWORD);
    assert_eq!(status, 200, "{value}");
    (value, jar)
}

fn csrf_of(value: &Value) -> String {
    value["csrf_token"]
        .as_str()
        .expect("csrf token")
        .to_string()
}

fn authed(jar: &HashMap<String, String>, csrf: &str) -> Vec<(String, String)> {
    json_headers(jar, &[("X-CSRF-Token", csrf)])
}

fn request_reset(server: &TestServer, email: &str) -> (u16, Value) {
    let (response, value) = server.json(
        "POST",
        "/v1/auth/password/reset/request",
        &header(&[]),
        Some(&json!({"email": email})),
    );
    (response.status, value)
}

fn confirm_reset(server: &TestServer, token: &str, password: &str) -> u16 {
    let (response, _) = server.json(
        "POST",
        "/v1/auth/password/reset/confirm",
        &header(&[]),
        Some(&json!({"token": token, "password": password})),
    );
    response.status
}

#[test]
fn required_email_verification_gates_signin_and_token_is_single_use() {
    let server = TestServer::start("verify", |config, _| {
        config.require_email_verification = true;
    });
    let (status, value) = signup(&server, "verify@example.com", PASSWORD);
    assert_eq!(status, 202, "{value}");
    assert_eq!(value["verification_sent"], true);
    assert!(server.mail_text().contains("/verify?token="));
    assert!(!server.mail_text().contains(PASSWORD));
    let token = server.mail_token("/verify?");
    let (blocked, value, _) = signin(&server, "verify@example.com", PASSWORD);
    assert_eq!(blocked, 403, "{value}");
    assert_eq!(value["error"]["code"], "email_verification_required");
    let (wrong, value, _) = signin(&server, "verify@example.com", "wrong-password-123");
    assert_eq!(wrong, 401);
    assert_eq!(
        value["error"]["message"],
        "the email or password is incorrect"
    );
    let verified = server.call("GET", &format!("/verify?token={token}"), &[], "");
    assert_eq!(verified.status, 200);
    let replay = server.call("GET", &format!("/verify?token={token}"), &[], "");
    assert_eq!(replay.status, 400);
    let (status, value, jar) = signin(&server, "verify@example.com", PASSWORD);
    assert_eq!(status, 200, "{value}");
    assert!(jar.contains_key("hutch_session"));
    let account = server.call("GET", "/account", &headers_with_cookie(&jar, &[]), "");
    assert_eq!(account.status, 200);
    assert!(!account.body.contains("Not verified"));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn signup_for_existing_email_is_generic_and_keeps_original_password() {
    let server = TestServer::start("duplicate-signup", |_, _| {});
    let (first, first_body) = signup(&server, "taken@example.com", PASSWORD);
    let before = server.mail_text().len();
    let (second, second_body) = signup(&server, "TAKEN@example.com", NEW_PASSWORD);
    assert_eq!(first, 202);
    assert_eq!(second, 202);
    assert_eq!(first_body, second_body);
    let stored: Value =
        serde_json::from_str(&std::fs::read_to_string(&server.data_file).expect("store"))
            .expect("json");
    assert_eq!(stored["accounts"].as_array().unwrap().len(), 1);
    let added = &server.mail_text()[before..];
    assert!(added.contains("already exists"));
    assert!(!added.contains("/verify?token="));
    let (wrong, _, _) = signin(&server, "taken@example.com", NEW_PASSWORD);
    assert_eq!(wrong, 401);
    let (right, value, _) = signin(&server, "taken@example.com", PASSWORD);
    assert_eq!(right, 200, "{value}");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn reset_request_is_generic_and_token_is_single_use() {
    let server = TestServer::start("reset", |_, _| {});
    let (_value, jar) = signed_in(&server, "reset@example.com");
    let (status_a, body_a) = request_reset(&server, "missing@example.com");
    let (status_b, body_b) = request_reset(&server, "reset@example.com");
    assert_eq!(status_a, 202);
    assert_eq!(status_b, 202);
    assert_eq!(body_a, body_b);
    let token = server.mail_token("/reset?");
    assert!(!server.mail_text().contains(PASSWORD));
    assert_eq!(confirm_reset(&server, &token, "short"), 400);
    assert_eq!(confirm_reset(&server, &token, NEW_PASSWORD), 200);
    assert_eq!(
        confirm_reset(&server, &token, "another-long-password-77"),
        400
    );
    let sessions = server.json("GET", "/v1/auth/sessions", &json_headers(&jar, &[]), None);
    assert_eq!(sessions.0.status, 401);
    let (old_pw, _, _) = signin(&server, "reset@example.com", PASSWORD);
    assert_eq!(old_pw, 401);
    let (new_pw, value, _) = signin(&server, "reset@example.com", NEW_PASSWORD);
    assert_eq!(new_pw, 200, "{value}");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn reset_tokens_expire_and_new_requests_supersede_old_ones() {
    let server = TestServer::start("reset-expiry", |_, _| {});
    let _ = signup(&server, "expiry@example.com", PASSWORD);
    let _ = request_reset(&server, "expiry@example.com");
    let expired = server.mail_token("/reset?");
    let _ = request_reset(&server, "expiry@example.com");
    let fresh = server.mail_token("/reset?");
    assert_ne!(fresh, expired);
    assert_eq!(confirm_reset(&server, &expired, NEW_PASSWORD), 400);
    server.advance(3601);
    assert_eq!(confirm_reset(&server, &fresh, NEW_PASSWORD), 400);
    let _ = request_reset(&server, "expiry@example.com");
    let current = server.mail_token("/reset?");
    assert_eq!(confirm_reset(&server, &current, NEW_PASSWORD), 200);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn password_change_revokes_sessions_and_old_password() {
    let server = TestServer::start("change", |_, _| {});
    let (value, jar) = signed_in(&server, "change@example.com");
    let csrf = csrf_of(&value);
    let headers = authed(&jar, &csrf);
    let wrong = server.json(
        "POST",
        "/v1/auth/password/change",
        &headers,
        Some(&json!({"current_password": "not-the-password-1", "new_password": NEW_PASSWORD})),
    );
    assert_eq!(wrong.0.status, 401, "{}", wrong.1);
    let changed = server.json(
        "POST",
        "/v1/auth/password/change",
        &headers,
        Some(&json!({"current_password": PASSWORD, "new_password": NEW_PASSWORD})),
    );
    assert_eq!(changed.0.status, 200, "{}", changed.1);
    let old_session = server.json("GET", "/v1/auth/sessions", &headers, None);
    assert_eq!(old_session.0.status, 401);
    let (old_pw, _, _) = signin(&server, "change@example.com", PASSWORD);
    assert_eq!(old_pw, 401);
    let (new_pw, value, _) = signin(&server, "change@example.com", NEW_PASSWORD);
    assert_eq!(new_pw, 200, "{value}");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn account_token_rotation_requires_reauth_and_replaces_old_token() {
    let server = TestServer::start("rotate-token", |_, _| {});
    let (value, jar) = signed_in(&server, "rotate@example.com");
    let csrf = csrf_of(&value);
    let account_id = value["account_id"]
        .as_str()
        .expect("account id")
        .to_string();
    let headers = authed(&jar, &csrf);
    let no_reauth = server.json("POST", "/v1/auth/account-token/rotate", &headers, None);
    assert_eq!(no_reauth.0.status, 403);
    assert_eq!(no_reauth.1["error"]["code"], "reauth_required");
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let first = server.json("POST", "/v1/auth/account-token/rotate", &headers, None);
    assert_eq!(first.0.status, 200, "{}", first.1);
    let token_one = first.1["account_token"]
        .as_str()
        .expect("token")
        .to_string();
    assert!(token_one.starts_with("hat_"));
    let second = server.json("POST", "/v1/auth/account-token/rotate", &headers, None);
    let token_two = second.1["account_token"]
        .as_str()
        .expect("token")
        .to_string();
    let path = format!("/v1/accounts/{account_id}/entitlement");
    let old = server.json(
        "GET",
        &path,
        &header(&[("Authorization", &format!("Bearer {token_one}"))]),
        None,
    );
    assert_eq!(old.0.status, 401);
    let current = server.json(
        "GET",
        &path,
        &header(&[("Authorization", &format!("Bearer {token_two}"))]),
        None,
    );
    assert_eq!(current.0.status, 200, "{}", current.1);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn cross_account_sessions_are_isolated_and_revocation_requires_reauth() {
    let server = TestServer::start("sessions", |_, _| {});
    let (owner_value, owner_jar) = signed_in(&server, "owner@example.com");
    let (other_value, other_jar) = signed_in(&server, "other@example.com");
    let owner_csrf = csrf_of(&owner_value);
    let other_session = other_value["session_id"]
        .as_str()
        .expect("session")
        .to_string();
    let list = server.json(
        "GET",
        "/v1/auth/sessions",
        &json_headers(&owner_jar, &[]),
        None,
    );
    let sessions = list.1["sessions"].as_array().expect("sessions");
    assert!(!sessions.is_empty());
    assert!(
        sessions
            .iter()
            .all(|item| item["id"] != other_session.as_str())
    );
    assert!(sessions.iter().any(|item| item["current"] == true));
    let path = format!("/v1/auth/sessions/{other_session}");
    let headers = authed(&owner_jar, &owner_csrf);
    let no_reauth = server.json("DELETE", &path, &headers, None);
    assert_eq!(no_reauth.0.status, 403);
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let deleted = server.json("DELETE", &path, &headers, None);
    assert_eq!(deleted.0.status, 200, "{}", deleted.1);
    assert_eq!(deleted.1["revoked"], false);
    let still_valid = server.json(
        "GET",
        "/v1/auth/sessions",
        &json_headers(&other_jar, &[]),
        None,
    );
    assert_eq!(still_valid.0.status, 200);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn revoking_another_own_session_requires_reauth_and_ends_it() {
    let server = TestServer::start("revoke-other", |_, _| {});
    let _ = signup(&server, "owner@example.com", PASSWORD);
    let (_, first_value, first_jar) = signin(&server, "owner@example.com", PASSWORD);
    let (_, second_value, second_jar) = signin(&server, "owner@example.com", PASSWORD);
    let first_session = first_value["session_id"]
        .as_str()
        .expect("first")
        .to_string();
    let csrf = csrf_of(&second_value);
    let headers = authed(&second_jar, &csrf);
    let path = format!("/v1/auth/sessions/{first_session}");
    let no_reauth = server.json("DELETE", &path, &headers, None);
    assert_eq!(no_reauth.0.status, 403, "{}", no_reauth.1);
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let revoked = server.json("DELETE", &path, &headers, None);
    assert_eq!(revoked.0.status, 200, "{}", revoked.1);
    assert_eq!(revoked.1["revoked"], true);
    let gone = server.json(
        "GET",
        "/v1/auth/sessions",
        &json_headers(&first_jar, &[]),
        None,
    );
    assert_eq!(gone.0.status, 401);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn legacy_email_only_accounts_cannot_sign_in_with_a_password() {
    let server = TestServer::start("legacy", |_, _| {});
    let created = server.json(
        "POST",
        "/v1/accounts",
        &header(&[]),
        Some(&json!({"email": "legacy@example.com"})),
    );
    assert_eq!(created.0.status, 201, "{}", created.1);
    let duplicate = server.json(
        "POST",
        "/v1/accounts",
        &header(&[]),
        Some(&json!({"email": "LEGACY@example.com"})),
    );
    assert_eq!(duplicate.0.status, 409);
    let signin_response = server.json(
        "POST",
        "/v1/auth/signin",
        &header(&[]),
        Some(&json!({"email": "legacy@example.com", "password": PASSWORD})),
    );
    assert_eq!(signin_response.0.status, 401);
    let _ = std::fs::remove_dir_all(&server.dir);
}
