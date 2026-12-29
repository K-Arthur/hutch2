mod auth_support;

use std::collections::HashMap;

use auth_support::{TestServer, cookie_jar, form, headers_with_cookie, json_headers};
use serde_json::{Value, json};

const PASSWORD: &str = "correct-horse-battery-42";

fn api_signup(server: &TestServer, email: &str, password: &str) -> (u16, Value) {
    let headers = json_headers(&HashMap::new(), &[]);
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signup",
        &headers,
        Some(&json!({"email": email, "password": password})),
    );
    (response.status, value)
}

fn api_signin(
    server: &TestServer,
    email: &str,
    password: &str,
) -> (u16, Value, HashMap<String, String>) {
    let headers = json_headers(&HashMap::new(), &[]);
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": email, "password": password, "label": "test client"})),
    );
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    (response.status, value, jar)
}

fn signed_in(server: &TestServer, email: &str) -> (Value, HashMap<String, String>) {
    let (status, _) = api_signup(server, email, PASSWORD);
    assert_eq!(status, 202);
    let (status, value, jar) = api_signin(server, email, PASSWORD);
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

#[test]
fn web_signup_and_signin_set_hardened_cookies_and_hash_passwords() {
    let server = TestServer::start("web-flow", |_, _| {});
    let form_headers = vec![(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    let signup = server.call(
        "POST",
        "/web/signup",
        &form_headers,
        &form(&[("email", "web@example.com"), ("password", PASSWORD)]),
    );
    assert_eq!(signup.status, 303, "{}", signup.body);
    assert_eq!(signup.header("location"), Some("/signin?signup=1"));
    assert!(
        signup.set_cookies.is_empty(),
        "signup must not set a session"
    );
    let stored = std::fs::read_to_string(&server.data_file).expect("store");
    assert!(stored.contains("$argon2id$"));
    assert!(!stored.contains(PASSWORD));
    let signin = server.call(
        "POST",
        "/web/signin",
        &form_headers,
        &form(&[("email", "web@example.com"), ("password", PASSWORD)]),
    );
    assert_eq!(signin.status, 303, "{}", signin.body);
    assert_eq!(signin.header("location"), Some("/account"));
    let access = signin
        .set_cookies
        .iter()
        .find(|cookie| cookie.starts_with("hutch_session="))
        .expect("access cookie");
    let refresh = signin
        .set_cookies
        .iter()
        .find(|cookie| cookie.starts_with("hutch_refresh="))
        .expect("refresh cookie");
    assert!(
        access.contains("HttpOnly") && access.contains("SameSite=Lax") && access.contains("Path=/")
    );
    assert!(
        refresh.contains("HttpOnly")
            && refresh.contains("SameSite=Strict")
            && refresh.contains("Path=/")
    );
    assert!(!access.contains("Secure") && !refresh.contains("Secure"));
    let mut jar = HashMap::new();
    cookie_jar(&signin, &mut jar);
    assert!(!stored.contains(jar.get("hutch_session").unwrap()));
    assert!(!stored.contains(jar.get("hutch_refresh").unwrap()));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn account_page_and_web_trial_use_session_and_csrf() {
    let server = TestServer::start("web-account", |_, _| {});
    let (_, jar) = signed_in(&server, "trial-web@example.com");
    let headers = headers_with_cookie(&jar, &[]);
    let account = server.call("GET", "/account", &headers, "");
    assert_eq!(account.status, 200);
    assert!(account.body.contains("trial-web@example.com"));
    assert!(account.body.contains("name=\"csrf_token\""));
    assert!(!account.body.contains("hat_"));
    assert!(!account.body.contains("?token="));
    let marker = "name=\"csrf_token\" value=\"";
    let start = account.body.find(marker).expect("csrf hidden input") + marker.len();
    let end = account.body[start..].find('"').unwrap() + start;
    let csrf = account.body[start..end].to_string();
    let origin = format!("http://127.0.0.1:{}", server.port);
    let trial = server.call(
        "POST",
        "/web/trial",
        &headers_with_cookie(&jar, &[("Origin", &origin)]),
        &form(&[("csrf_token", &csrf)]),
    );
    assert_eq!(trial.status, 303, "{}", trial.body);
    let account = server.call("GET", "/account", &headers, "");
    assert!(account.body.contains("trialing"));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn refresh_rotates_tokens_and_replay_after_grace_revokes_session() {
    let server = TestServer::start("refresh", |_, _| {});
    let (value, mut jar) = signed_in(&server, "refresh@example.com");
    let csrf = csrf_of(&value);
    let old_refresh = jar.get("hutch_refresh").expect("refresh").clone();
    let rotated = server.json("POST", "/v1/auth/refresh", &authed(&jar, &csrf), None);
    assert_eq!(rotated.0.status, 200, "{}", rotated.1);
    cookie_jar(&rotated.0, &mut jar);
    assert_ne!(old_refresh, *jar.get("hutch_refresh").expect("new refresh"));
    let mut replay_jar = HashMap::new();
    replay_jar.insert("hutch_refresh".to_string(), old_refresh.clone());
    let early = server.json(
        "POST",
        "/v1/auth/refresh",
        &authed(&replay_jar, &csrf),
        None,
    );
    assert_eq!(early.0.status, 401);
    assert_eq!(early.1["error"]["code"], "refresh_in_progress");
    let still_valid = server.json("GET", "/v1/auth/sessions", &json_headers(&jar, &[]), None);
    assert_eq!(still_valid.0.status, 200, "grace window keeps the session");
    server.advance(6);
    let replay = server.json(
        "POST",
        "/v1/auth/refresh",
        &authed(&replay_jar, &csrf),
        None,
    );
    assert_eq!(replay.0.status, 401);
    let after = server.json("GET", "/v1/auth/sessions", &json_headers(&jar, &[]), None);
    assert_eq!(
        after.0.status, 401,
        "reuse outside grace revokes the session"
    );
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn signout_revokes_the_session_and_clears_cookies() {
    let server = TestServer::start("signout", |_, _| {});
    let (value, mut jar) = signed_in(&server, "signout@example.com");
    let csrf = csrf_of(&value);
    let old_access = jar.get("hutch_session").expect("access").clone();
    let headers = authed(&jar, &csrf);
    let signout = server.json("POST", "/v1/auth/signout", &headers, None);
    assert_eq!(signout.0.status, 200);
    assert!(
        signout
            .0
            .set_cookies
            .iter()
            .filter(|cookie| cookie.contains("Max-Age=0"))
            .count()
            >= 2
    );
    cookie_jar(&signout.0, &mut jar);
    assert!(jar.is_empty());
    let mut stale = HashMap::new();
    stale.insert("hutch_session".to_string(), old_access);
    let (expired, value) =
        server.json("GET", "/v1/auth/sessions", &json_headers(&stale, &[]), None);
    assert_eq!(expired.status, 401);
    assert_eq!(value["error"]["code"], "session_expired");
    let (missing, value) = server.json(
        "GET",
        "/v1/auth/sessions",
        &json_headers(&HashMap::new(), &[]),
        None,
    );
    assert_eq!(missing.status, 401);
    assert_eq!(value["error"]["code"], "sign_in_required");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn csrf_and_origin_are_enforced_on_cookie_mutations() {
    let server = TestServer::start("csrf", |_, _| {});
    let (value, jar) = signed_in(&server, "csrf@example.com");
    let csrf = csrf_of(&value);
    let (missing, value) = server.json(
        "POST",
        "/v1/auth/logout-all",
        &json_headers(&jar, &[]),
        None,
    );
    assert_eq!(missing.status, 403);
    assert_eq!(value["error"]["code"], "csrf_failed");
    let wrong = [("X-CSRF-Token", "wrong")];
    let (wrong, _) = server.json(
        "POST",
        "/v1/auth/logout-all",
        &json_headers(&jar, &wrong),
        None,
    );
    assert_eq!(wrong.status, 403);
    let origin = [
        ("X-CSRF-Token", csrf.as_str()),
        ("Origin", "http://evil.example"),
    ];
    let (evil, value) = server.json(
        "POST",
        "/v1/auth/reauth",
        &json_headers(&jar, &origin),
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(evil.status, 403);
    assert_eq!(value["error"]["code"], "origin_mismatch");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn logout_all_requires_recent_reauth_and_revokes_every_session() {
    let server = TestServer::start("logout-all", |_, _| {});
    let (value, mut jar) = signed_in(&server, "logout@example.com");
    let csrf = csrf_of(&value);
    let auth = authed(&jar, &csrf);
    let (no_reauth, value) = server.json("POST", "/v1/auth/logout-all", &auth, None);
    assert_eq!(no_reauth.status, 403);
    assert_eq!(value["error"]["code"], "reauth_required");
    let (reauth, value) = server.json(
        "POST",
        "/v1/auth/reauth",
        &auth,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.status, 200, "{value}");
    let (logout, value) = server.json("POST", "/v1/auth/logout-all", &auth, None);
    assert_eq!(logout.status, 200, "{value}");
    assert!(value["revoked"].as_u64().unwrap_or(0) >= 1);
    cookie_jar(&logout, &mut jar);
    assert!(jar.is_empty());
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn throttling_is_uniform_for_known_and_unknown_emails() {
    let server = TestServer::start("throttle", |_, _| {});
    let _ = api_signup(&server, "known@example.com", PASSWORD);
    let headers = json_headers(&HashMap::new(), &[]);
    for email in ["known@example.com", "nobody@example.com"] {
        for _ in 0..5 {
            let (response, _) = server.json(
                "POST",
                "/v1/auth/signin",
                &headers,
                Some(&json!({"email": email, "password": "wrong-password-123"})),
            );
            assert_eq!(response.status, 401);
        }
        let (locked, value) = server.json(
            "POST",
            "/v1/auth/signin",
            &headers,
            Some(&json!({"email": email, "password": "wrong-password-123"})),
        );
        assert_eq!(locked.status, 429, "{value}");
    }
    let (still_locked, _) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": "known@example.com", "password": PASSWORD})),
    );
    assert_eq!(still_locked.status, 429, "correct password stays locked");
    let _ = std::fs::remove_dir_all(&server.dir);
}
