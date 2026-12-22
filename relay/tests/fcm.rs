mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};

use hutch_relay::client::SystemHttp;
use hutch_relay::jwt::RsaSigner;
use hutch_relay::server::RelayState;
use support::*;

struct FakeSigner;

impl RsaSigner for FakeSigner {
    fn sign_rs256(&self, _pem: &str, message: &[u8]) -> Result<Vec<u8>, String> {
        Ok(message.to_vec())
    }
}

fn state(json: &serde_json::Value, signer: Arc<dyn RsaSigner>) -> Arc<RelayState> {
    let config = runtime_config(&json.to_string());
    Arc::new(RelayState::new(config, Arc::new(SystemHttp), signer).expect("state"))
}

fn registered(state: &RelayState, token: &str) -> String {
    let headers = [("Authorization", "Bearer register-secret-token")];
    let created = state.handle(&request(
        "POST",
        "/v1/register",
        &headers,
        register_body("fcm", token),
    ));
    assert_eq!(created.status, 201);
    let body: serde_json::Value = serde_json::from_slice(&created.body).expect("json");
    let endpoint = body["endpoint"].as_str().expect("endpoint");
    endpoint
        .split("/v1/push/")
        .nth(1)
        .expect("token")
        .to_string()
}

fn push(state: &RelayState, token: &str, topic: &str) -> hutch_relay::Response {
    state.handle(&push_request(
        &format!("/v1/push/{token}"),
        topic,
        ciphertext(),
    ))
}

fn assert_fcm_message(send: &hutch_relay::Request, state: &RelayState) {
    assert_eq!(send.method, "POST");
    assert_eq!(send.path, "/v1/projects/hutch-test/messages:send");
    assert!(send.headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("authorization") && value == "Bearer tok-1"
    }));
    let body: serde_json::Value = serde_json::from_slice(&send.body).expect("fcm json");
    assert_eq!(body["message"]["token"], "device-token-secret-1234");
    assert!(body["message"].get("notification").is_none());
    assert_eq!(body["message"]["data"]["kind"], "hutch_relay");
    assert_eq!(body["message"]["data"]["encoding"], "aes128gcm");
    assert_eq!(
        body["message"]["data"]["body"],
        hutch_relay::jwt::base64url(&ciphertext())
    );
    assert_eq!(body["message"]["data"]["topic"], "topic-hmac-123");
    assert_eq!(body["message"]["android"]["priority"], "high");
    assert_eq!(body["message"]["android"]["collapse_key"], "topic-hmac-123");
    assert_eq!(body["message"]["android"]["ttl"], "600s");
    let metrics = String::from_utf8(
        state
            .handle(&request("GET", "/metrics", &[], Vec::new()))
            .body,
    )
    .expect("metrics");
    assert!(metrics.contains("hutch_relay_pushes_ok_total 1"));
    assert!(!metrics.contains("device-token-secret-1234"));
    assert!(!metrics.contains("topic-hmac-123"));
}

#[test]
fn forwards_opaque_ciphertext_to_fcm_without_content_or_raw_ids() {
    let token_server = fake_provider(|_| {
        (
            200,
            r#"{"access_token":"tok-1","expires_in":3600}"#.to_string(),
        )
    });
    let send_server = fake_provider(|_| {
        (
            200,
            r#"{"name":"projects/hutch-test/messages/1"}"#.to_string(),
        )
    });
    let json = with_fcm(
        base_config("http://relay.example"),
        &send_server.url(),
        &format!("{}/token", token_server.url()),
    );
    let state = state(&json, Arc::new(FakeSigner));
    let token = registered(&state, "device-token-secret-1234");
    assert_eq!(push(&state, &token, "topic-hmac-123").status, 201);
    assert_eq!(token_server.take_requests().len(), 1);
    let sends = send_server.take_requests();
    assert_eq!(sends.len(), 1);
    assert_fcm_message(&sends[0], &state);
}

fn spawn_eight_pushes(state: &Arc<RelayState>, token: &str) {
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let state = Arc::clone(state);
            let token = token.to_string();
            std::thread::spawn(move || push(&state, &token, "topic-hmac-123").status)
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().expect("join"), 201);
    }
}

#[test]
fn single_flights_fcm_token_fetch_and_maps_gone_answers() {
    let token_calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&token_calls);
    let token_server = fake_provider(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(100));
        (
            200,
            r#"{"access_token":"tok-1","expires_in":3600}"#.to_string(),
        )
    });
    let status = Arc::new(AtomicU16::new(200));
    let send_status = Arc::clone(&status);
    let send_server =
        fake_provider(move |_| (send_status.load(Ordering::SeqCst), "{}".to_string()));
    let json = with_fcm(
        base_config("http://relay.example"),
        &send_server.url(),
        &format!("{}/token", token_server.url()),
    );
    let state = state(&json, Arc::new(FakeSigner));
    let token = registered(&state, "device-token-secret-1234");
    spawn_eight_pushes(&state, &token);
    assert_eq!(
        token_calls.load(Ordering::SeqCst),
        1,
        "token fetch was not single-flighted"
    );
    status.store(404, Ordering::SeqCst);
    assert_eq!(push(&state, &token, "topic-hmac-123").status, 410);
    status.store(500, Ordering::SeqCst);
    assert_eq!(push(&state, &token, "topic-hmac-123").status, 502);
}

#[test]
fn rate_limits_per_endpoint_and_rejects_bad_requests() {
    let send_server = fake_provider(|_| (200, "{}".to_string()));
    let token_server = fake_provider(|_| {
        (
            200,
            r#"{"access_token":"tok-1","expires_in":3600}"#.to_string(),
        )
    });
    let mut json = with_fcm(
        base_config("http://relay.example"),
        &send_server.url(),
        &format!("{}/token", token_server.url()),
    );
    json["rate_limit_per_minute"] = serde_json::json!(2);
    let state = state(&json, Arc::new(FakeSigner));
    let token = registered(&state, "device-token-secret-1234");
    assert_eq!(push(&state, &token, "topic-hmac-123").status, 201);
    assert_eq!(push(&state, &token, "topic-hmac-123").status, 201);
    assert_eq!(push(&state, &token, "topic-hmac-123").status, 429);
    let other = registered(&state, "device-token-secret-5678");
    assert_eq!(push(&state, &other, "topic-hmac-456").status, 201);
    let fresh = registered(&state, "device-token-secret-9999");
    let bad_encoding = state.handle(&request(
        "POST",
        &format!("/v1/push/{fresh}"),
        &[("Content-Encoding", "gzip")],
        ciphertext(),
    ));
    assert_eq!(bad_encoding.status, 400);
    let bad_ttl = state.handle(&request(
        "POST",
        &format!("/v1/push/{fresh}"),
        &[("Content-Encoding", "aes128gcm"), ("TTL", "99999999999")],
        ciphertext(),
    ));
    assert_eq!(bad_ttl.status, 400);
    let missing = state.handle(&push_request("/v1/push/v1.k1.bad", "topic", ciphertext()));
    assert_eq!(missing.status, 404);
}
