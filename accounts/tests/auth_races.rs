mod auth_shared;
mod auth_support;

use std::collections::HashMap;

use auth_shared::{Shared, csrf_of, signup_in};
use auth_support::{call_at, cookie_jar, json_headers};
use hutch_accounts::auth::totp;
use serde_json::json;

const PASSWORD: &str = "correct-horse-battery-42";
const START_CLOCK: u64 = 1_800_000_000;

fn enroll_mfa(shared: &Shared, email: &str) -> (String, Vec<String>, String) {
    let (value, jar) = signup_in(shared, 0, email);
    let csrf = csrf_of(&value);
    let auth = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
    let reauth = shared.json(
        0,
        "POST",
        "/v1/auth/reauth",
        &auth,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let enroll = shared.json(0, "POST", "/v1/auth/mfa/enroll", &auth, None);
    assert_eq!(enroll.0.status, 200, "{}", enroll.1);
    let secret = enroll.1["secret"].as_str().expect("secret").to_string();
    let step = START_CLOCK / totp::PERIOD_SECONDS;
    let code = totp::code_for_step(&secret, step).expect("code");
    let confirm = shared.json(
        0,
        "POST",
        "/v1/auth/mfa/confirm",
        &auth,
        Some(&json!({"code": code})),
    );
    assert_eq!(confirm.0.status, 200, "{}", confirm.1);
    let codes = confirm.1["recovery_codes"]
        .as_array()
        .expect("codes")
        .iter()
        .map(|code| code.as_str().unwrap().to_string())
        .collect();
    (secret, codes, csrf)
}

fn start_mfa_challenge(shared: &Shared, email: &str) -> HashMap<String, String> {
    let empty = json_headers(&HashMap::new(), &[]);
    let (response, value) = shared.json(
        0,
        "POST",
        "/v1/auth/signin",
        &empty,
        Some(&json!({"email": email, "password": PASSWORD})),
    );
    assert_eq!(response.status, 202, "{value}");
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    jar
}

fn concurrent_recovery_statuses(
    shared: &Shared,
    code: &str,
    jars: [HashMap<String, String>; 2],
) -> Vec<u16> {
    let port = shared.ports.0;
    let host = format!("127.0.0.1:{port}");
    let handles: Vec<_> = jars
        .into_iter()
        .map(|jar| {
            let headers = json_headers(&jar, &[]);
            let host = host.clone();
            let body = json!({"code": "", "recovery_code": code}).to_string();
            std::thread::spawn(move || {
                call_at(port, &host, "POST", "/v1/auth/mfa/verify", &headers, &body)
            })
        })
        .collect();
    let mut statuses: Vec<u16> = handles
        .into_iter()
        .map(|handle| handle.join().expect("thread").status)
        .collect();
    statuses.sort();
    statuses
}

#[test]
fn recovery_code_can_only_be_used_once_under_concurrent_verify() {
    let shared = Shared::start("recovery-race");
    let (_secret, codes, _csrf) = enroll_mfa(&shared, "race-mfa@example.com");
    shared.advance(30);
    let jar_a = start_mfa_challenge(&shared, "race-mfa@example.com");
    let jar_b = start_mfa_challenge(&shared, "race-mfa@example.com");
    let statuses = concurrent_recovery_statuses(&shared, &codes[0], [jar_a, jar_b]);
    assert_eq!(statuses, vec![200, 401]);
    let _ = std::fs::remove_dir_all(&shared.dir);
}

#[test]
fn concurrent_session_revocation_never_leaves_usable_access() {
    let shared = Shared::start("revoke-race");
    let (value, jar) = signup_in(&shared, 0, "revoke@example.com");
    let csrf = csrf_of(&value);
    let session_id = value["session_id"].as_str().expect("session").to_string();
    let auth = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
    let reauth = shared.json(
        0,
        "POST",
        "/v1/auth/reauth",
        &auth,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200);
    let path = format!("/v1/auth/sessions/{session_id}");
    let port_a = shared.ports.0;
    let port_b = shared.ports.1;
    let host_a = format!("127.0.0.1:{port_a}");
    let host_b = format!("127.0.0.1:{port_b}");
    let revoke_auth = auth.clone();
    let revoke =
        std::thread::spawn(move || call_at(port_a, &host_a, "DELETE", &path, &revoke_auth, ""));
    let read_headers = json_headers(&jar, &[]);
    let read = std::thread::spawn(move || {
        call_at(
            port_b,
            &host_b,
            "GET",
            "/v1/auth/sessions",
            &read_headers,
            "",
        )
    });
    let revoke_response = revoke.join().expect("thread");
    let read_response = read.join().expect("thread");
    assert_eq!(revoke_response.status, 200);
    assert!(read_response.status == 200 || read_response.status == 401);
    let after = shared.json(
        1,
        "GET",
        "/v1/auth/sessions",
        &json_headers(&jar, &[]),
        None,
    );
    assert_eq!(after.0.status, 401, "revocation is final on every instance");
    let _ = std::fs::remove_dir_all(&shared.dir);
}
