mod auth_mfa_support;
mod auth_support;

use std::collections::HashMap;

use auth_mfa_support::{
    NEW_PASSWORD, PASSWORD, code_at, recovery_codes, setup_mfa, start_mfa_signin, verify_mfa,
};
use auth_support::{TestServer, cookie_jar, json_headers};
use serde_json::json;

fn signin_value(status: u16, value: &serde_json::Value, expected: u16) {
    assert_eq!(status, expected, "{value}");
}

#[test]
fn enrollment_requires_reauth_and_returns_recovery_codes_once() {
    let server = TestServer::start("mfa-enroll", |_, _| {});
    let (value, jar) = auth_mfa_support::signs_up_and_in(&server, "enroll@example.com");
    let csrf = value["csrf_token"].as_str().expect("csrf");
    let headers = json_headers(&jar, &[("X-CSRF-Token", csrf)]);
    let denied = server.json("POST", "/v1/auth/mfa/enroll", &headers, None);
    assert_eq!(denied.0.status, 403);
    assert_eq!(denied.1["error"]["code"], "reauth_required");
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let enroll = server.json("POST", "/v1/auth/mfa/enroll", &headers, None);
    assert_eq!(enroll.0.status, 200, "{}", enroll.1);
    let secret = enroll.1["secret"].as_str().expect("secret");
    let uri = enroll.1["otpauth_uri"].as_str().unwrap_or("");
    assert!(uri.starts_with("otpauth://totp/Hutch%3Aenroll%40example.com?"));
    let wrong = server.json(
        "POST",
        "/v1/auth/mfa/confirm",
        &headers,
        Some(&json!({"code": "000000"})),
    );
    assert_eq!(wrong.0.status, 401);
    let confirm = server.json(
        "POST",
        "/v1/auth/mfa/confirm",
        &headers,
        Some(&json!({"code": code_at(&server, secret)})),
    );
    assert_eq!(confirm.0.status, 200, "{}", confirm.1);
    let codes = recovery_codes(&confirm.1);
    assert_eq!(codes.len(), 10);
    assert_eq!(
        codes
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        10
    );
    let again = server.json(
        "POST",
        "/v1/auth/mfa/confirm",
        &headers,
        Some(&json!({"code": code_at(&server, secret)})),
    );
    assert_eq!(again.0.status, 409);
    let status = server.json("GET", "/v1/auth/mfa", &json_headers(&jar, &[]), None);
    assert_eq!(status.1["enabled"], true);
    assert_eq!(status.1["recovery_codes_remaining"], 10);
    let stored = std::fs::read_to_string(&server.data_file).expect("store");
    assert!(!stored.contains(&codes[0]));
    assert!(!stored.contains(PASSWORD));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn signin_requires_mfa_and_rejects_totp_replay() {
    let server = TestServer::start("mfa-signin", |_, _| {});
    let setup = setup_mfa(&server, "mfa@example.com");
    let (response, value, mut jar) = start_mfa_signin(&server, "mfa@example.com");
    signin_value(response.status, &value, 202);
    assert_eq!(value["mfa_required"], true);
    assert!(jar.contains_key("hutch_mfa") && !jar.contains_key("hutch_session"));
    assert!(
        response
            .set_cookies
            .iter()
            .filter(|c| c.starts_with("hutch_session="))
            .all(|c| c.contains("Max-Age=0"))
    );
    assert_eq!(verify_mfa(&server, &mut jar, "000000", "").0, 401);
    let code = code_at(&server, &setup.secret);
    let (status, value) = verify_mfa(&server, &mut jar, &code, "");
    assert_eq!(status, 200, "{value}");
    assert!(jar.contains_key("hutch_session") && !jar.contains_key("hutch_mfa"));
    let (_, _, mut second) = start_mfa_signin(&server, "mfa@example.com");
    assert_eq!(verify_mfa(&server, &mut second, &code, "").0, 401);
    server.advance(30);
    let next = code_at(&server, &setup.secret);
    assert_eq!(verify_mfa(&server, &mut second, &next, "").0, 200);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn recovery_codes_sign_in_once_and_reuse_is_refused() {
    let server = TestServer::start("mfa-recovery", |_, _| {});
    let setup = setup_mfa(&server, "recover@example.com");
    let (_, _, mut first) = start_mfa_signin(&server, "recover@example.com");
    let (status, value) = verify_mfa(&server, &mut first, "", &setup.codes[0]);
    assert_eq!(status, 200, "{value}");
    let (_, _, mut second) = start_mfa_signin(&server, "recover@example.com");
    assert_eq!(verify_mfa(&server, &mut second, "", &setup.codes[0]).0, 401);
    let (status, value) = verify_mfa(&server, &mut second, &setup.codes[1], "");
    assert_eq!(status, 200, "{value}");
    let status = server.json("GET", "/v1/auth/mfa", &json_headers(&first, &[]), None);
    assert_eq!(status.1["recovery_codes_remaining"], 8);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn five_bad_codes_invalidate_the_challenge_and_lock_mfa() {
    let server = TestServer::start("mfa-lock", |_, _| {});
    let setup = setup_mfa(&server, "lock@example.com");
    let (_, _, mut jar) = start_mfa_signin(&server, "lock@example.com");
    for _ in 0..4 {
        assert_eq!(verify_mfa(&server, &mut jar, "000000", "").0, 401);
    }
    let headers = json_headers(&jar, &[]);
    let (last, value) = server.json(
        "POST",
        "/v1/auth/mfa/verify",
        &headers,
        Some(&json!({"code": "000000"})),
    );
    assert_eq!(last.status, 401);
    assert_eq!(value["error"]["code"], "mfa_challenge_invalid");
    let (_, _, mut retry) = start_mfa_signin(&server, "lock@example.com");
    let code = code_at(&server, &setup.secret);
    assert_eq!(verify_mfa(&server, &mut retry, &code, "").0, 429);
    server.advance(31);
    let next = code_at(&server, &setup.secret);
    assert_eq!(verify_mfa(&server, &mut retry, &next, "").0, 200);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn reauth_requires_the_mfa_factor() {
    let server = TestServer::start("mfa-reauth", |_, _| {});
    let setup = setup_mfa(&server, "reauth@example.com");
    server.advance(301);
    let headers = setup.authed();
    let logout = server.json("POST", "/v1/auth/logout-all", &headers, None);
    assert_eq!(logout.0.status, 403);
    assert_eq!(logout.1["error"]["code"], "reauth_required");
    let missing = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(missing.0.status, 403);
    assert_eq!(missing.1["error"]["code"], "mfa_required");
    let wrong = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD, "code": "000000"})),
    );
    assert_eq!(wrong.0.status, 401);
    let code = code_at(&server, &setup.secret);
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD, "code": code})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn password_change_requires_the_mfa_factor_and_keeps_mfa_on() {
    let server = TestServer::start("mfa-change", |_, _| {});
    let setup = setup_mfa(&server, "change-mfa@example.com");
    let headers = setup.authed();
    let weak = server.json(
        "POST",
        "/v1/auth/password/change",
        &headers,
        Some(&json!({"current_password": PASSWORD, "new_password": NEW_PASSWORD})),
    );
    assert_eq!(weak.0.status, 403);
    assert_eq!(weak.1["error"]["code"], "mfa_required");
    let next = code_at(&server, &setup.secret);
    let changed = server.json(
        "POST",
        "/v1/auth/password/change",
        &headers,
        Some(&json!({
            "current_password": PASSWORD,
            "new_password": NEW_PASSWORD,
            "code": next
        })),
    );
    assert_eq!(changed.0.status, 200, "{}", changed.1);
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &json_headers(&HashMap::new(), &[]),
        Some(&json!({"email": "change-mfa@example.com", "password": NEW_PASSWORD})),
    );
    assert_eq!(response.status, 202, "{value}");
    assert_eq!(value["mfa_required"], true);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn password_reset_does_not_bypass_mfa() {
    let server = TestServer::start("mfa-reset", |_, _| {});
    let setup = setup_mfa(&server, "reset-mfa@example.com");
    let headers = json_headers(&HashMap::new(), &[]);
    let request = server.json(
        "POST",
        "/v1/auth/password/reset/request",
        &headers,
        Some(&json!({"email": "reset-mfa@example.com"})),
    );
    assert_eq!(request.0.status, 202);
    let token = server.mail_token("/reset?");
    let confirm = server.json(
        "POST",
        "/v1/auth/password/reset/confirm",
        &headers,
        Some(&json!({"token": token, "password": NEW_PASSWORD})),
    );
    assert_eq!(confirm.0.status, 200, "{}", confirm.1);
    let old = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": "reset-mfa@example.com", "password": PASSWORD})),
    );
    assert_eq!(old.0.status, 401);
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": "reset-mfa@example.com", "password": NEW_PASSWORD})),
    );
    assert_eq!(response.status, 202, "{value}");
    assert_eq!(value["mfa_required"], true);
    assert!(
        response
            .set_cookies
            .iter()
            .filter(|c| c.starts_with("hutch_session="))
            .all(|c| c.contains("Max-Age=0"))
    );
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    let (status, value) = verify_mfa(&server, &mut jar, "", &setup.codes[0]);
    assert_eq!(status, 200, "{value}");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn disabling_mfa_requires_reauth_and_rotating_codes_invalidates_old_ones() {
    let server = TestServer::start("mfa-rotate", |_, _| {});
    let setup = setup_mfa(&server, "rotate-mfa@example.com");
    server.advance(301);
    let headers = setup.authed();
    let no_reauth = server.json("POST", "/v1/auth/mfa/recovery-codes", &headers, None);
    assert_eq!(no_reauth.0.status, 403);
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD, "code": code_at(&server, &setup.secret)})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let rotated = server.json("POST", "/v1/auth/mfa/recovery-codes", &headers, None);
    assert_eq!(rotated.0.status, 200, "{}", rotated.1);
    let newest: Vec<String> = rotated.1["recovery_codes"]
        .as_array()
        .expect("codes")
        .iter()
        .map(|code| code.as_str().unwrap().to_string())
        .collect();
    let (_, _, mut old_jar) = start_mfa_signin(&server, "rotate-mfa@example.com");
    assert_eq!(
        verify_mfa(&server, &mut old_jar, "", &setup.codes[0]).0,
        401
    );
    let (status, value) = verify_mfa(&server, &mut old_jar, "", &newest[0]);
    assert_eq!(status, 200, "{value}");
    server.advance(30);
    let disable = server.json("POST", "/v1/auth/mfa/disable", &headers, None);
    assert_eq!(disable.0.status, 200, "{}", disable.1);
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &json_headers(&HashMap::new(), &[]),
        Some(&json!({"email": "rotate-mfa@example.com", "password": PASSWORD})),
    );
    assert_eq!(response.status, 200, "{value}");
    let _ = std::fs::remove_dir_all(&server.dir);
}
