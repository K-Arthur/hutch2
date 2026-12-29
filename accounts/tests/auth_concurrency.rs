mod auth_shared;
mod auth_support;

use std::collections::HashMap;

use auth_shared::{PASSWORD, Shared, csrf_of, signup_in};
use auth_support::{call_at, cookie_jar, json_headers};
use serde_json::json;

#[test]
fn sessions_reauth_and_throttling_are_shared_between_instances() {
    let shared = Shared::start("shared-store");
    let (value, jar) = signup_in(&shared, 0, "shared@example.com");
    let csrf = csrf_of(&value);
    let session_id = value["session_id"].as_str().expect("session").to_string();
    let headers = json_headers(&jar, &[]);
    let listed = shared.json(1, "GET", "/v1/auth/sessions", &headers, None);
    assert_eq!(
        listed.0.status, 200,
        "second instance sees the session: {}",
        listed.1
    );
    let auth = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
    let reauth = shared.json(
        1,
        "POST",
        "/v1/auth/reauth",
        &auth,
        Some(&json!({"password": PASSWORD})),
    );
    assert_eq!(reauth.0.status, 200, "{}", reauth.1);
    let delete_path = format!("/v1/auth/sessions/{session_id}");
    let revoked = shared.json(1, "DELETE", &delete_path, &auth, None);
    assert_eq!(revoked.0.status, 200, "{}", revoked.1);
    let after = shared.json(0, "GET", "/v1/auth/sessions", &headers, None);
    assert_eq!(
        after.0.status, 401,
        "revocation must propagate to the first instance"
    );
    let empty = json_headers(&HashMap::new(), &[]);
    for attempt in 0..5 {
        let instance = attempt % 2;
        let (response, _) = shared.json(
            instance,
            "POST",
            "/v1/auth/signin",
            &empty,
            Some(&json!({"email": "probe@example.com", "password": "wrong-password-123"})),
        );
        assert_eq!(response.status, 401);
    }
    let (locked, value) = shared.json(
        1,
        "POST",
        "/v1/auth/signin",
        &empty,
        Some(&json!({"email": "probe@example.com", "password": "wrong-password-123"})),
    );
    assert_eq!(locked.status, 429, "{value}");
    let stored = std::fs::read_to_string(&shared.data_file).expect("store");
    assert!(stored.contains("$argon2id$"));
    let _ = std::fs::remove_dir_all(&shared.dir);
}

#[test]
fn concurrent_refresh_has_one_winner_and_keeps_the_session_alive() {
    let shared = Shared::start("refresh-race");
    let (value, mut jar) = signup_in(&shared, 0, "race@example.com");
    let csrf = csrf_of(&value);
    let headers = json_headers(&jar, &[("X-CSRF-Token", csrf.as_str())]);
    let port = shared.ports.0;
    let host = format!("127.0.0.1:{port}");
    let first = {
        let headers = headers.clone();
        let host = host.clone();
        std::thread::spawn(move || call_at(port, &host, "POST", "/v1/auth/refresh", &headers, ""))
    };
    let second = {
        let headers = headers.clone();
        std::thread::spawn(move || call_at(port, &host, "POST", "/v1/auth/refresh", &headers, ""))
    };
    let one = first.join().expect("thread");
    let two = second.join().expect("thread");
    let mut statuses = vec![one.status, two.status];
    statuses.sort();
    assert_eq!(
        statuses,
        vec![200, 401],
        "one refresh wins and one is stale"
    );
    let (winner, loser) = if one.status == 200 {
        (one, two)
    } else {
        (two, one)
    };
    assert!(loser.body.contains("refresh_in_progress"), "{}", loser.body);
    cookie_jar(&winner, &mut jar);
    let sessions = shared.json(
        1,
        "GET",
        "/v1/auth/sessions",
        &json_headers(&jar, &[]),
        None,
    );
    assert_eq!(sessions.0.status, 200, "{}", sessions.1);
    let _ = std::fs::remove_dir_all(&shared.dir);
}

fn concurrent_reset_statuses(shared: &Shared, token: &str) -> Vec<u16> {
    let bodies = [
        json!({"token": token, "password": "first-new-password-11"}).to_string(),
        json!({"token": token, "password": "second-new-password-22"}).to_string(),
    ];
    let port = shared.ports.0;
    let host = format!("127.0.0.1:{port}");
    let handles: Vec<_> = bodies
        .into_iter()
        .map(|body| {
            let headers = json_headers(&HashMap::new(), &[]);
            let host = host.clone();
            std::thread::spawn(move || {
                call_at(
                    port,
                    &host,
                    "POST",
                    "/v1/auth/password/reset/confirm",
                    &headers,
                    &body,
                )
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
fn reset_token_is_consumed_once_under_concurrent_confirmation() {
    let shared = Shared::start("reset-race");
    let _ = signup_in(&shared, 0, "token@example.com");
    let empty = json_headers(&HashMap::new(), &[]);
    let request = shared.json(
        0,
        "POST",
        "/v1/auth/password/reset/request",
        &empty,
        Some(&json!({"email": "token@example.com"})),
    );
    assert_eq!(request.0.status, 202);
    let token = shared.mail_tokens("/reset?").pop().expect("token");
    assert_eq!(concurrent_reset_statuses(&shared, &token), vec![200, 400]);
    let (first, _) = shared.json(
        1,
        "POST",
        "/v1/auth/signin",
        &empty,
        Some(&json!({"email": "token@example.com", "password": "first-new-password-11"})),
    );
    let (second, _) = shared.json(
        1,
        "POST",
        "/v1/auth/signin",
        &empty,
        Some(&json!({"email": "token@example.com", "password": "second-new-password-22"})),
    );
    assert_eq!(
        [first.status, second.status]
            .iter()
            .filter(|s| **s == 200)
            .count(),
        1
    );
    let _ = std::fs::remove_dir_all(&shared.dir);
}
