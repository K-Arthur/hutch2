mod auth_support;

use std::collections::HashMap;

use auth_support::{TestServer, form, json_headers};
use serde_json::{Value, json};

const PASSWORD: &str = "correct-horse-battery-42";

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

#[test]
fn malformed_and_html_inputs_are_rejected_or_escaped() {
    let server = TestServer::start("escape", |_, _| {});
    let json_headers = header(&[]);
    let response = server.call("POST", "/v1/auth/signin", &json_headers, "{not-json");
    assert_eq!(response.status, 400);
    let form_headers = [(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    let body = form(&[("email", "<script>@example.com"), ("password", "short")]);
    let response = server.call("POST", "/web/signup", &form_headers, &body);
    assert_eq!(response.status, 400);
    assert!(!response.body.contains("<script>"));
    let reset = server.call(
        "GET",
        "/reset?token=%3Cscript%3Ealert(1)%3C/script%3E",
        &[],
        "",
    );
    assert_eq!(reset.status, 200);
    assert!(!reset.body.contains("<script>"));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn verification_resend_is_generic_and_issues_a_fresh_single_use_token() {
    let server = TestServer::start("resend-verify", |config, _| {
        config.require_email_verification = true;
    });
    let _ = signup(&server, "resend@example.com", PASSWORD);
    let old_token = server.mail_token("/verify?");
    let (known, known_body) = server.json(
        "POST",
        "/v1/auth/email/verify/request",
        &header(&[]),
        Some(&json!({"email": "resend@example.com"})),
    );
    let (unknown, unknown_body) = server.json(
        "POST",
        "/v1/auth/email/verify/request",
        &header(&[]),
        Some(&json!({"email": "nobody@example.com"})),
    );
    assert_eq!(known.status, 202);
    assert_eq!(unknown.status, 202);
    assert_eq!(known_body, unknown_body);
    let fresh = server.mail_token("/verify?");
    assert_ne!(fresh, old_token);
    let consumed_old = server.call("GET", &format!("/verify?token={old_token}"), &[], "");
    assert_eq!(consumed_old.status, 400);
    let consumed_new = server.call("GET", &format!("/verify?token={fresh}"), &[], "");
    assert_eq!(consumed_new.status, 200);
    let _ = std::fs::remove_dir_all(&server.dir);
}
