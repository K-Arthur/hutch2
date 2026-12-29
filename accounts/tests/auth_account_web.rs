mod auth_support;

use std::collections::HashMap;

use auth_support::{TestServer, cookie_jar, form, headers_with_cookie, json_headers};
use serde_json::json;

const PASSWORD: &str = "correct-horse-battery-42";

fn signed_in(server: &TestServer, email: &str) -> (serde_json::Value, HashMap<String, String>) {
    let headers = json_headers(&HashMap::new(), &[]);
    let (signup, body) = server.json(
        "POST",
        "/v1/auth/signup",
        &headers,
        Some(&json!({"email": email, "password": PASSWORD})),
    );
    assert_eq!(signup.status, 202, "{body}");
    let (signin, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": email, "password": PASSWORD})),
    );
    assert_eq!(signin.status, 200, "{value}");
    let mut jar = HashMap::new();
    cookie_jar(&signin, &mut jar);
    (value, jar)
}

fn web_form(
    server: &TestServer,
    jar: &HashMap<String, String>,
    path: &str,
    fields: &[(&str, &str)],
) -> auth_support::RawResponse {
    let form_headers = [(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    if jar.is_empty() {
        return server.call("POST", path, &form_headers, &form(fields));
    }
    let origin = format!("http://127.0.0.1:{}", server.port);
    let headers = headers_with_cookie(jar, &[("Origin", &origin)]);
    server.call("POST", path, &headers, &form(fields))
}

fn extract(body: &str, marker: &str) -> String {
    let start = body.find(marker).expect("marker") + marker.len();
    body[start..start + body[start..].find('"').unwrap()].to_string()
}

#[test]
fn web_email_change_form_replaces_the_login_address() {
    let server = TestServer::start("web-email-form", |_, _| {});
    let (_, mut jar) = signed_in(&server, "webchange@example.com");
    let account = server.call("GET", "/account", &headers_with_cookie(&jar, &[]), "");
    let csrf = extract(&account.body, "name=\"csrf_token\" value=\"");
    let reauth = web_form(
        &server,
        &jar,
        "/web/reauth",
        &[("csrf_token", &csrf), ("password", PASSWORD)],
    );
    assert_eq!(reauth.status, 303, "{}", reauth.body);
    let change = web_form(
        &server,
        &jar,
        "/web/email/change",
        &[("csrf_token", &csrf), ("new_email", "webnew%40example.com")],
    );
    assert_eq!(change.status, 303, "{}", change.body);
    let token = server.mail_token("/verify-email?");
    let confirm = server.call("GET", &format!("/verify-email?token={token}"), &[], "");
    assert_eq!(confirm.status, 303);
    assert_eq!(confirm.header("location"), Some("/signin?email_changed=1"));
    let login = web_form(
        &server,
        &HashMap::new(),
        "/web/signin",
        &[("email", "webnew%40example.com"), ("password", PASSWORD)],
    );
    assert_eq!(login.status, 303);
    cookie_jar(&login, &mut jar);
    let page = server.call("GET", "/account", &headers_with_cookie(&jar, &[]), "");
    assert!(page.body.contains("webnew@example.com"));
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn web_account_delete_form_erases_the_account() {
    let server = TestServer::start("web-delete-form", |_, _| {});
    let (_, jar) = signed_in(&server, "webdelete@example.com");
    let account = server.call("GET", "/account", &headers_with_cookie(&jar, &[]), "");
    let csrf = extract(&account.body, "name=\"csrf_token\" value=\"");
    let reauth = web_form(
        &server,
        &jar,
        "/web/reauth",
        &[("csrf_token", &csrf), ("password", PASSWORD)],
    );
    assert_eq!(reauth.status, 303);
    let delete = web_form(
        &server,
        &jar,
        "/web/account/delete",
        &[
            ("csrf_token", &csrf),
            ("confirm", "webdelete%40example.com"),
            ("password", PASSWORD),
        ],
    );
    assert_eq!(delete.status, 303, "{}", delete.body);
    assert_eq!(delete.header("location"), Some("/signin?deleted=1"));
    let gone = web_form(
        &server,
        &HashMap::new(),
        "/web/signin",
        &[("email", "webdelete%40example.com"), ("password", PASSWORD)],
    );
    assert_eq!(gone.status, 401);
    let _ = std::fs::remove_dir_all(&server.dir);
}
