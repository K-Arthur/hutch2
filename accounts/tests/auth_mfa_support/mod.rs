#![allow(dead_code)]

use std::collections::HashMap;

use crate::auth_support::{RawResponse, TestServer, cookie_jar, json_headers};
use hutch_accounts::auth::totp;
use serde_json::{Value, json};

pub const PASSWORD: &str = "correct-horse-battery-42";
pub const NEW_PASSWORD: &str = "new-password-value-42";

pub fn signs_up_and_in(server: &TestServer, email: &str) -> (Value, HashMap<String, String>) {
    let headers = json_headers(&HashMap::new(), &[]);
    let (signup, signup_body) = server.json(
        "POST",
        "/v1/auth/signup",
        &headers,
        Some(&json!({"email": email, "password": PASSWORD})),
    );
    assert_eq!(signup.status, 202, "{signup_body}");
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": email, "password": PASSWORD})),
    );
    assert_eq!(response.status, 200, "{value}");
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    (value, jar)
}

pub fn code_at(server: &TestServer, secret: &str) -> String {
    totp::code_for_step(secret, server.now() / totp::PERIOD_SECONDS).expect("totp code")
}

pub struct MfaSetup {
    pub jar: HashMap<String, String>,
    pub csrf: String,
    pub secret: String,
    pub codes: Vec<String>,
}

impl MfaSetup {
    pub fn authed(&self) -> Vec<(String, String)> {
        json_headers(&self.jar, &[("X-CSRF-Token", self.csrf.as_str())])
    }
}

pub fn setup_mfa(server: &TestServer, email: &str) -> MfaSetup {
    let (value, jar) = signs_up_and_in(server, email);
    let csrf = value["csrf_token"].as_str().expect("csrf").to_string();
    let headers = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
    let reauth = server.json(
        "POST",
        "/v1/auth/reauth",
        &headers,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let (secret, codes) = enroll_and_confirm(server, &headers);
    server.advance(30);
    MfaSetup {
        jar,
        csrf,
        secret,
        codes,
    }
}

fn enroll_and_confirm(server: &TestServer, headers: &[(String, String)]) -> (String, Vec<String>) {
    let enroll = server.json("POST", "/v1/auth/mfa/enroll", headers, None);
    assert_eq!(enroll.0.status, 200, "{}", enroll.1);
    let secret = enroll.1["secret"].as_str().expect("secret").to_string();
    let confirm = server.json(
        "POST",
        "/v1/auth/mfa/confirm",
        headers,
        Some(&json!({"code": code_at(server, &secret)})),
    );
    assert_eq!(confirm.0.status, 200, "{}", confirm.1);
    let codes = confirm.1["recovery_codes"]
        .as_array()
        .expect("codes")
        .iter()
        .map(|value| value.as_str().expect("code").to_string())
        .collect();
    (secret, codes)
}

pub fn start_mfa_signin(
    server: &TestServer,
    email: &str,
) -> (RawResponse, Value, HashMap<String, String>) {
    let headers = json_headers(&HashMap::new(), &[]);
    let (response, value) = server.json(
        "POST",
        "/v1/auth/signin",
        &headers,
        Some(&json!({"email": email, "password": PASSWORD, "label": "second device"})),
    );
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    (response, value, jar)
}

pub fn verify_mfa(
    server: &TestServer,
    jar: &mut HashMap<String, String>,
    code: &str,
    recovery: &str,
) -> (u16, Value) {
    let headers = json_headers(jar, &[]);
    let (response, value) = server.json(
        "POST",
        "/v1/auth/mfa/verify",
        &headers,
        Some(&json!({"code": code, "recovery_code": recovery})),
    );
    cookie_jar(&response, jar);
    (response.status, value)
}

pub fn recovery_codes(value: &Value) -> Vec<String> {
    value["recovery_codes"]
        .as_array()
        .expect("codes")
        .iter()
        .map(|code| code.as_str().expect("code").to_string())
        .collect()
}
