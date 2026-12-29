mod auth_mfa_support;
mod auth_support;

use std::collections::HashMap;

use auth_mfa_support::{
    PASSWORD, code_at, setup_mfa, signs_up_and_in, start_mfa_signin, verify_mfa,
};
use auth_support::{TestServer, cookie_jar, form, headers_with_cookie};
use hutch_accounts::auth::totp;

fn hidden_value(body: &str, marker: &str) -> String {
    let start = body.find(marker).expect("marker") + marker.len();
    let end = body[start..].find('"').unwrap();
    body[start..start + end].to_string()
}

fn tag_value(body: &str, marker: &str) -> String {
    let start = body.find(marker).expect("marker") + marker.len();
    let end = body[start..].find('<').unwrap();
    body[start..start + end].to_string()
}

fn web_post(
    server: &TestServer,
    jar: &HashMap<String, String>,
    origin: &str,
    path: &str,
    fields: &[(&str, &str)],
) -> auth_support::RawResponse {
    let headers = headers_with_cookie(jar, &[("Origin", origin)]);
    server.call("POST", path, &headers, &form(fields))
}

#[test]
fn totp_accepts_one_step_of_skew_and_rejects_two_steps() {
    let server = TestServer::start("mfa-skew", |_, _| {});
    let setup = setup_mfa(&server, "skew@example.com");
    server.advance(30);
    let (_, _, mut jar) = start_mfa_signin(&server, "skew@example.com");
    let step = server.now() / totp::PERIOD_SECONDS;
    let previous = totp::code_for_step(&setup.secret, step - 1).expect("code");
    let (status, value) = verify_mfa(&server, &mut jar, &previous, "");
    assert_eq!(status, 200, "one step of skew is accepted: {value}");
    let (_, _, mut jar) = start_mfa_signin(&server, "skew@example.com");
    let future = totp::code_for_step(&setup.secret, step + 2).expect("code");
    assert_eq!(verify_mfa(&server, &mut jar, &future, "").0, 401);
    let _ = std::fs::remove_dir_all(&server.dir);
}

#[test]
fn web_account_page_enrolls_mfa_and_signs_in_with_recovery_code() {
    let server = TestServer::start("mfa-web", |_, _| {});
    let origin = format!("http://127.0.0.1:{}", server.port);
    let (_, jar) = signs_up_and_in(&server, "webmfa@example.com");
    let page = server.call("GET", "/account", &headers_with_cookie(&jar, &[]), "");
    let csrf = hidden_value(&page.body, "name=\"csrf_token\" value=\"");
    let reauth = web_post(
        &server,
        &jar,
        &origin,
        "/web/reauth",
        &[("csrf_token", &csrf), ("password", PASSWORD)],
    );
    assert_eq!(reauth.status, 303, "{}", reauth.body);
    let enroll = web_post(
        &server,
        &jar,
        &origin,
        "/web/mfa/enroll",
        &[("csrf_token", &csrf)],
    );
    assert_eq!(enroll.status, 200);
    let secret = tag_value(&enroll.body, "data-mfa-secret>");
    let confirm = web_post(
        &server,
        &jar,
        &origin,
        "/web/mfa/confirm",
        &[("csrf_token", &csrf), ("code", &code_at(&server, &secret))],
    );
    assert_eq!(confirm.status, 200);
    let recovery = tag_value(&confirm.body, "<li>");
    let mut fresh = HashMap::new();
    let signin = web_post(
        &server,
        &fresh,
        &origin,
        "/web/signin",
        &[("email", "webmfa%40example.com"), ("password", PASSWORD)],
    );
    cookie_jar(&signin, &mut fresh);
    assert_eq!(signin.status, 303);
    assert_eq!(signin.header("location"), Some("/mfa"));
    let accepted = web_post(
        &server,
        &fresh,
        &origin,
        "/web/mfa",
        &[("recovery_code", &recovery)],
    );
    assert_eq!(accepted.status, 303, "{}", accepted.body);
    assert_eq!(accepted.header("location"), Some("/account"));
    cookie_jar(&accepted, &mut fresh);
    let page = server.call("GET", "/account", &headers_with_cookie(&fresh, &[]), "");
    assert!(page.body.contains("Two-step verification"));
    assert!(page.body.contains(">On<"));
    let _ = std::fs::remove_dir_all(&server.dir);
}
