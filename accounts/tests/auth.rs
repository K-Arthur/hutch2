mod auth_support;

use std::collections::HashMap;

use auth_support::{RawResponse, TestServer, cookie_jar, form, headers_with_cookie, json_headers};
use serde_json::{Value, json};

const PASSWORD: &str = "correct-horse-battery-42";

fn api_signup(server: &TestServer, email: &str) -> (RawResponse, Value) {
    let headers = json_headers(&HashMap::new(), &[]);
    server.json(
        "POST",
        "/v1/auth/signup",
        &headers,
        Some(&json!({"email": email, "password": PASSWORD})),
    )
}

fn api_signin(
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

fn csrf_of(value: &Value) -> String {
    value["csrf_token"]
        .as_str()
        .expect("csrf token")
        .to_string()
}

fn header(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    json_headers(&HashMap::new(), extra)
}

fn web_signup(server: &TestServer, email: &str) -> (RawResponse, HashMap<String, String>) {
    let headers = header(&[("Content-Type", "application/x-www-form-urlencoded")]);
    let response = server.call(
        "POST",
        "/web/signup",
        &headers,
        &form(&[("email", email), ("password", PASSWORD)]),
    );
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    (response, jar)
}

#[test]
fn web_signup_sets_hardened_cookies_and_hashes_password() {
    let server = TestServer::start("web-signup", |_, _| {});
    let (response, jar) = web_signup(&server, "web@example.com");
    assert_eq!(response.status, 303, "{}", response.body);
    assert_eq!(response.header("location"), Some("/account"));
    assert!(!response.header("location").unwrap().contains("token"));
    assert_eq!(response.set_cookies.len(), 2, "{:?}", response.set_cookies);
    let access = response
        .set_cookies
        .iter()
        .find(|c| c.starts_with("hutch_session="))
        .expect("access");
    let refresh = response
        .set_cookies
        .iter()
        .find(|c| c.starts_with("hutch_refresh="))
        .expect("refresh");
    assert!(
        access.contains("HttpOnly") && access.contains("SameSite=Lax") && access.contains("Path=/")
    );
    assert!(
        refresh.contains("HttpOnly")
            && refresh.contains("SameSite=Strict")
            && refresh.contains("Path=/v1/auth")
    );
    assert!(!access.contains("Secure"));
    let stored = std::fs::read_to_string(&server.data_file).expect("store");
    assert!(stored.contains("$argon2id$"));
    assert!(!stored.contains(PASSWORD));
    assert!(!stored.contains(jar.get("hutch_session").unwrap()));
    assert!(!stored.contains(jar.get("hutch_refresh").unwrap()));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn account_page_and_web_trial_use_session_and_csrf() {
    let server = TestServer::start("web-trial", |_, _| {});
    let (_, jar) = web_signup(&server, "trial-web@example.com");
    let headers = headers_with_cookie(&jar, &[]);
    let account = server.call("GET", "/account", &headers, "");
    assert_eq!(account.status, 200);
    assert!(account.body.contains("trial-web@example.com"));
    assert!(account.body.contains("name=\"csrf_token\""));
    assert!(!account.body.contains("hat_"));
    assert!(!account.body.contains("account_token"));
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
fn refresh_rotates_tokens_and_replay_revokes_the_session() {
    let server = TestServer::start("refresh", |_, _| {});
    let _ = api_signup(&server, "refresh@example.com");
    let (response, value, mut jar) = api_signin(&server, "refresh@example.com", PASSWORD);
    assert_eq!(response.status, 200, "{value}");
    let csrf = csrf_of(&value);
    let old_refresh = jar.get("hutch_refresh").expect("refresh").clone();
    let headers = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
    let (rotated, rotated_value) = server.json("POST", "/v1/auth/refresh", &headers, None);
    assert_eq!(rotated.status, 200, "{rotated_value}");
    cookie_jar(&rotated, &mut jar);
    assert_ne!(old_refresh, *jar.get("hutch_refresh").expect("new refresh"));
    let mut replay_jar = HashMap::new();
    replay_jar.insert("hutch_refresh".to_string(), old_refresh);
    let replay_headers = json_headers(&replay_jar, &[("X-CSRF-Token", csrf.as_str())]);
    let (replay, _) = server.json("POST", "/v1/auth/refresh", &replay_headers, None);
    assert_eq!(replay.status, 401);
    let after = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
    let (after_replay, _) = server.json("POST", "/v1/auth/refresh", &after, None);
    assert_eq!(
        after_replay.status, 401,
        "session must be revoked after replay"
    );
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn signout_revokes_the_session_and_clears_cookies() {
    let server = TestServer::start("signout", |_, _| {});
    let _ = api_signup(&server, "signout@example.com");
    let (_, value, mut jar) = api_signin(&server, "signout@example.com", PASSWORD);
    let csrf = csrf_of(&value);
    let old_access = jar.get("hutch_session").expect("access").clone();
    let headers = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
    let (signout, _) = server.json("POST", "/v1/auth/signout", &headers, None);
    assert_eq!(signout.status, 200);
    assert!(signout.set_cookies.iter().any(|c| c.contains("Max-Age=0")));
    cookie_jar(&signout, &mut jar);
    assert!(jar.is_empty());
    let mut stale = HashMap::new();
    stale.insert("hutch_session".to_string(), old_access);
    let (expired, value) =
        server.json("GET", "/v1/auth/sessions", &json_headers(&stale, &[]), None);
    assert_eq!(expired.status, 401);
    assert_eq!(value["error"]["code"], "session_expired");
    let (missing, value) = server.json("GET", "/v1/auth/sessions", &header(&[]), None);
    assert_eq!(missing.status, 401);
    assert_eq!(value["error"]["code"], "sign_in_required");
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn csrf_and_origin_are_enforced_on_cookie_mutations() {
    let server = TestServer::start("csrf", |_, _| {});
    let _ = api_signup(&server, "csrf@example.com");
    let (_, value, jar) = api_signin(&server, "csrf@example.com", PASSWORD);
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
    let _ = api_signup(&server, "logout@example.com");
    let (_, value, mut jar) = api_signin(&server, "logout@example.com", PASSWORD);
    let csrf = csrf_of(&value);
    let auth = [("X-CSRF-Token", csrf.as_str())];
    let (no_reauth, value) = server.json(
        "POST",
        "/v1/auth/logout-all",
        &json_headers(&jar, &auth),
        None,
    );
    assert_eq!(no_reauth.status, 403);
    assert_eq!(value["error"]["code"], "reauth_required");
    let (reauth, value) = server.json(
        "POST",
        "/v1/auth/reauth",
        &json_headers(&jar, &auth),
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.status, 200, "{value}");
    let (logout, value) = server.json(
        "POST",
        "/v1/auth/logout-all",
        &json_headers(&jar, &auth),
        None,
    );
    assert_eq!(logout.status, 200, "{value}");
    assert!(value["revoked"].as_u64().unwrap_or(0) >= 1);
    cookie_jar(&logout, &mut jar);
    assert!(jar.is_empty());
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn throttling_is_uniform_for_known_and_unknown_emails() {
    let server = TestServer::start("throttle", |_, _| {});
    let _ = api_signup(&server, "known@example.com");
    let headers = header(&[]);
    for _ in 0..5 {
        let (response, _) = server.json(
            "POST",
            "/v1/auth/signin",
            &headers,
            Some(&json!({"email": "known@example.com", "password": "wrong-password-123"})),
        );
        assert_eq!(response.status, 401);
    }
    let (locked, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": "known@example.com", "password": "wrong-password-123"})),
    );
    assert_eq!(locked.status, 429, "{value}");
    for _ in 0..5 {
        let (response, _) = server.json(
            "POST",
            "/v1/auth/signin",
            &headers,
            Some(&json!({"email": "nobody@example.com", "password": "wrong-password-123"})),
        );
        assert_eq!(response.status, 401);
    }
    let (unknown_locked, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": "nobody@example.com", "password": "wrong-password-123"})),
    );
    assert_eq!(unknown_locked.status, 429, "{value}");
    let (still_locked, _) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": "known@example.com", "password": PASSWORD})),
    );
    assert_eq!(
        still_locked.status, 429,
        "correct password stays locked during lockout"
    );
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn insecure_origin_and_proxy_configurations_are_refused() {
    let mut config = hutch_accounts::server::Config {
        listen: "127.0.0.1:0".to_string(),
        data_file: std::env::temp_dir().join(format!("hutch-auth-cfg-{}.json", std::process::id())),
        ..Default::default()
    };
    config.public_origin = Some("http://example.com".to_string());
    assert!(hutch_accounts::server::AccountService::open(&config).is_err());
    config.public_origin = Some("https://hutch.example".to_string());
    config.secure_cookies = false;
    assert!(hutch_accounts::server::AccountService::open(&config).is_err());
    config.secure_cookies = true;
    config.public_origin = None;
    config.trusted_proxy = true;
    assert!(hutch_accounts::server::AccountService::open(&config).is_err());
    config.public_origin = Some("https://hutch.example".to_string());
    assert!(hutch_accounts::server::AccountService::open(&config).is_ok());
    config.public_origin = Some("http://127.0.0.1:8080".to_string());
    config.secure_cookies = false;
    config.trusted_proxy = false;
    assert!(hutch_accounts::server::AccountService::open(&config).is_ok());
}

#[test]
fn secure_cookies_are_marked_when_tls_origin_is_configured() {
    let server = TestServer::start("secure-cookie", |config, _| {
        config.public_origin = Some("https://hutch.example".to_string());
        config.secure_cookies = true;
    });
    let (response, value) = api_signup(&server, "tls@example.com");
    assert_eq!(response.status, 201, "{value}");
    assert!(response.set_cookies.len() >= 2);
    assert!(
        response
            .set_cookies
            .iter()
            .all(|cookie| cookie.contains("Secure"))
    );
    let _ = std::fs::remove_dir_all(&server.dir);
}
