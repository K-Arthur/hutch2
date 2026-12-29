mod auth_support;

use std::collections::HashMap;

use auth_support::{RawResponse, TestServer, cookie_jar, form, json_headers};
use serde_json::{Value, json};

const PASSWORD: &str = "correct-horse-battery-42";
const NEW_PASSWORD: &str = "new-password-value-42";

fn signup(server: &TestServer, email: &str) -> (RawResponse, Value) {
    let headers = json_headers(&HashMap::new(), &[]);
    server.json(
        "POST",
        "/v1/auth/signup",
        &headers,
        Some(&json!({"email": email, "password": PASSWORD})),
    )
}

fn signin(
    server: &TestServer,
    email: &str,
    password: &str,
) -> (RawResponse, Value, HashMap<String, String>) {
    let headers = json_headers(&HashMap::new(), &[]);
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": email, "password": password})),
    );
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    (response, value, jar)
}

fn header(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    json_headers(&HashMap::new(), extra)
}

fn request_reset(server: &TestServer, email: &str) -> Value {
    let (response, value) = server.json(
        "POST",
        "/v1/auth/password/reset/request",
        &header(&[]),
        Some(&json!({"email": email})),
    );
    assert_eq!(response.status, 202, "{value}");
    value
}

fn confirm_reset(server: &TestServer, token: &str, password: &str) -> RawResponse {
    let (response, _) = server.json(
        "POST",
        "/v1/auth/password/reset/confirm",
        &header(&[]),
        Some(&json!({"token": token, "password": password})),
    );
    response
}

#[test]
fn required_email_verification_gates_signin_and_token_is_single_use() {
    let server = TestServer::start("verify", |config, _| {
        config.require_email_verification = true;
    });
    let (response, value) = signup(&server, "verify@example.com");
    assert_eq!(response.status, 201, "{value}");
    assert_eq!(value["verification_required"], true);
    assert!(response.set_cookies.is_empty());
    assert!(server.mail_text().contains("/verify?token="));
    assert!(!server.mail_text().contains(PASSWORD));
    let token = server.mail_token("/verify?");
    let (blocked, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &header(&[]),
        Some(&json!({"email": "verify@example.com", "password": PASSWORD})),
    );
    assert_eq!(blocked.status, 403, "{value}");
    assert_eq!(value["error"]["code"], "email_verification_required");
    let (verified, value) = server.json(
        "POST",
        "/v1/auth/email/verify",
        &header(&[]),
        Some(&json!({"token": token})),
    );
    assert_eq!(verified.status, 200, "{value}");
    let (replay, _) = server.json(
        "POST",
        "/v1/auth/email/verify",
        &header(&[]),
        Some(&json!({"token": token})),
    );
    assert_eq!(replay.status, 400);
    let (response, value, jar) = signin(&server, "verify@example.com", PASSWORD);
    assert_eq!(response.status, 200, "{value}");
    assert!(jar.contains_key("hutch_session"));
    let account = server.call(
        "GET",
        "/account",
        &auth_support::headers_with_cookie(&jar, &[]),
        "",
    );
    assert_eq!(account.status, 200);
    assert!(!account.body.contains("not verified"));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn signup_without_mail_or_verification_requirement_signs_in_directly() {
    let server = TestServer::start("no-mail", |config, _| {
        config.mail_command = None;
    });
    let (response, value) = signup(&server, "nomail@example.com");
    assert_eq!(response.status, 201, "{value}");
    assert_eq!(value["verification_sent"], false);
    assert_eq!(value["verification_required"], false);
    assert!(!response.set_cookies.is_empty());
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn reset_request_is_generic_and_token_is_single_use() {
    let server = TestServer::start("reset", |config, dir| {
        let clock = dir.join("clock");
        std::fs::write(&clock, "1800000000").expect("clock");
        config.clock_file = Some(clock);
    });
    let _ = signup(&server, "reset@example.com");
    let (_, value, jar) = signin(&server, "reset@example.com", PASSWORD);
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    assert_eq!(
        request_reset(&server, "missing@example.com")["message"],
        "If an account exists for that email, a reset link has been sent."
    );
    assert_eq!(
        request_reset(&server, "reset@example.com")["status"],
        "accepted"
    );
    let token = server.mail_token("/reset?");
    assert!(!server.mail_text().contains(PASSWORD));
    assert_eq!(confirm_reset(&server, &token, "short").status, 400);
    assert_eq!(confirm_reset(&server, &token, NEW_PASSWORD).status, 200);
    assert_eq!(
        confirm_reset(&server, &token, "another-long-password-77").status,
        400
    );
    let sessions = server.json(
        "GET",
        "/v1/auth/sessions",
        &json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]),
        None,
    );
    assert_eq!(sessions.0.status, 401);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn reset_replaces_the_password_and_expired_tokens_are_refused() {
    let server = TestServer::start("reset-expiry", |config, dir| {
        let clock = dir.join("clock");
        std::fs::write(&clock, "1800000000").expect("clock");
        config.clock_file = Some(clock);
    });
    let _ = signup(&server, "reset@example.com");
    let _ = request_reset(&server, "reset@example.com");
    let expired = server.mail_token("/reset?");
    std::fs::write(server.dir.join("clock"), "1800003602").expect("advance clock");
    assert_eq!(confirm_reset(&server, &expired, NEW_PASSWORD).status, 400);
    let _ = request_reset(&server, "reset@example.com");
    let token = server.mail_token("/reset?");
    assert_ne!(token, expired);
    assert_eq!(confirm_reset(&server, &token, NEW_PASSWORD).status, 200);
    let (old_pw, _) = server.json(
        "POST",
        "/v1/auth/signin",
        &header(&[]),
        Some(&json!({"email": "reset@example.com", "password": PASSWORD})),
    );
    assert_eq!(old_pw.status, 401);
    let (new_pw, value, _jar) = signin(&server, "reset@example.com", NEW_PASSWORD);
    assert_eq!(new_pw.status, 200, "{value}");
    assert_eq!(
        confirm_reset(&server, &token, "third-long-password-555").status,
        400
    );
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn password_change_revokes_sessions_and_old_password() {
    let server = TestServer::start("change", |_, _| {});
    let _ = signup(&server, "change@example.com");
    let (_, value, jar) = signin(&server, "change@example.com", PASSWORD);
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    let headers = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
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
    let old_pw = server.json(
        "POST",
        "/v1/auth/signin",
        &header(&[]),
        Some(&json!({"email": "change@example.com", "password": PASSWORD})),
    );
    assert_eq!(old_pw.0.status, 401);
    let (new_pw, value, _) = signin(&server, "change@example.com", NEW_PASSWORD);
    assert_eq!(new_pw.status, 200, "{value}");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn account_token_rotation_requires_reauth_and_old_token_is_replaced() {
    let server = TestServer::start("rotate-token", |_, _| {});
    let (_, signup_value) = signup(&server, "rotate@example.com");
    let account_id = signup_value["account_id"]
        .as_str()
        .expect("account id")
        .to_string();
    let (_, value, jar) = signin(&server, "rotate@example.com", PASSWORD);
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    let headers = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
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
    let rotated = server.json("POST", "/v1/auth/account-token/rotate", &headers, None);
    assert_eq!(rotated.0.status, 200, "{}", rotated.1);
    let token = rotated.1["account_token"]
        .as_str()
        .expect("legacy token")
        .to_string();
    assert!(token.starts_with("hat_"));
    let auth = header(&[("Authorization", &format!("Bearer {token}"))]);
    let entitlement = server.json(
        "GET",
        &format!("/v1/accounts/{account_id}/entitlement"),
        &auth,
        None,
    );
    assert_eq!(entitlement.0.status, 200, "{}", entitlement.1);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn cross_account_session_ids_are_not_revocable_or_listed() {
    let server = TestServer::start("sessions", |_, _| {});
    let _ = signup(&server, "owner@example.com");
    let _ = signup(&server, "other@example.com");
    let (_, owner_value, owner_jar) = signin(&server, "owner@example.com", PASSWORD);
    let (_, other_value, other_jar) = signin(&server, "other@example.com", PASSWORD);
    let owner_csrf = owner_value["csrf_token"]
        .as_str()
        .expect("csrf")
        .to_string();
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
    assert_eq!(list.0.status, 200, "{}", list.1);
    let sessions = list.1["sessions"].as_array().expect("sessions");
    assert!(!sessions.is_empty());
    assert!(sessions.iter().all(|s| s["id"] != other_session.as_str()));
    assert!(sessions.iter().any(|session| session["current"] == true));
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &json_headers(&owner_jar, &[("X-CSRF-Token", owner_csrf.as_str())]),
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let delete_path = format!("/v1/auth/sessions/{other_session}");
    let owner_headers = json_headers(&owner_jar, &[("X-CSRF-Token", owner_csrf.as_str())]);
    let deleted = server.json("DELETE", &delete_path, &owner_headers, None);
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
fn revoking_another_session_requires_reauth() {
    let server = TestServer::start("revoke-other", |_, _| {});
    let _ = signup(&server, "owner@example.com");
    let (_, first_value, first_jar) = signin(&server, "owner@example.com", PASSWORD);
    let (_, second_value, second_jar) = signin(&server, "owner@example.com", PASSWORD);
    let first_session = first_value["session_id"]
        .as_str()
        .expect("first")
        .to_string();
    let csrf = second_value["csrf_token"]
        .as_str()
        .expect("csrf")
        .to_string();
    let headers = json_headers(&second_jar, &[("X-CSRF-Token", csrf.as_str())]);
    let no_reauth = server.json(
        "DELETE",
        &format!("/v1/auth/sessions/{first_session}"),
        &headers,
        None,
    );
    assert_eq!(no_reauth.0.status, 403, "{}", no_reauth.1);
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let revoked = server.json(
        "DELETE",
        &format!("/v1/auth/sessions/{first_session}"),
        &headers,
        None,
    );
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
    let signin_response = server.json(
        "POST",
        "/v1/auth/signin",
        &header(&[]),
        Some(&json!({"email": "legacy@example.com", "password": PASSWORD})),
    );
    assert_eq!(signin_response.0.status, 401);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn malformed_and_html_escaped_inputs_are_rejected_or_escaped() {
    let server = TestServer::start("escape", |_, _| {});
    let headers = header(&[("Content-Type", "application/json")]);
    let response = server.call("POST", "/v1/auth/signin", &headers, "{not-json");
    assert_eq!(response.status, 400);
    let body = form(&[("email", "<script>@example.com"), ("password", "short")]);
    let response = server.call(
        "POST",
        "/web/signup",
        &header(&[("Content-Type", "application/x-www-form-urlencoded")]),
        &body,
    );
    assert_eq!(response.status, 400);
    assert!(!response.body.contains("<script>"));
    let _ = std::fs::remove_dir_all(&server.dir);
}
