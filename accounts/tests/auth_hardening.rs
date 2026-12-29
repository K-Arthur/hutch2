mod auth_support;

use std::collections::HashMap;

use auth_support::{TestServer, json_headers};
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
    auth_support::cookie_jar(&response, &mut jar);
    (response.status, value, jar)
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
fn secure_cookies_and_hsts_are_enabled_for_tls_origins() {
    let server = TestServer::start("secure-cookie", |config, _| {
        config.public_origin = Some("https://hutch.example".to_string());
        config.secure_cookies = true;
    });
    let (status, _) = api_signup(&server, "tls@example.com", PASSWORD);
    assert_eq!(status, 202);
    let (status, value, _) = api_signin(&server, "tls@example.com", PASSWORD);
    assert_eq!(status, 200, "{value}");
    let page = server.call("GET", "/signin", &[], "");
    assert!(page.set_cookies.is_empty());
    assert!(page.header("strict-transport-security").is_some());
    let headers = json_headers(&HashMap::new(), &[]);
    let (signin, _) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": "tls@example.com", "password": PASSWORD})),
    );
    assert_eq!(signin.status, 200);
    assert!(signin.set_cookies.len() >= 2);
    assert!(
        signin
            .set_cookies
            .iter()
            .all(|cookie| cookie.contains("Secure"))
    );
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn security_headers_reject_cross_origin_permissions() {
    let server = TestServer::start("headers", |_, _| {});
    let page = server.call("GET", "/signin", &[], "");
    assert_eq!(page.status, 200);
    assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(page.header("x-frame-options"), Some("DENY"));
    assert_eq!(page.header("referrer-policy"), Some("no-referrer"));
    assert!(
        page.header("content-security-policy")
            .is_some_and(|value| value.contains("default-src 'none'"))
    );
    assert!(page.header("access-control-allow-origin").is_none());
    let preflight = server.call("OPTIONS", "/v1/auth/signin", &[], "");
    assert_eq!(preflight.status, 405);
    assert!(preflight.header("access-control-allow-origin").is_none());
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn forged_host_header_cannot_poison_reset_links() {
    let server = TestServer::start("host-poison", |_, _| {});
    let _ = api_signup(&server, "poison@example.com", PASSWORD);
    let headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    let body = json!({"email": "poison@example.com"}).to_string();
    let response = server.call_with_host(
        "evil.example",
        "POST",
        "/v1/auth/password/reset/request",
        &headers,
        &body,
    );
    assert_eq!(response.status, 202, "{}", response.body);
    let mail = server.mail_text();
    assert!(mail.contains("/reset?token="));
    assert!(
        !mail.contains("evil.example"),
        "forged host leaked into mail"
    );
    assert!(mail.contains("http://127.0.0.1"));
    let _ = std::fs::remove_dir_all(&server.dir);
}
