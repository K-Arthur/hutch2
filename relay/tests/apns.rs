mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hutch_relay::client::SystemHttp;
use hutch_relay::jwt::OpenSslRsaSigner;
use hutch_relay::server::RelayState;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use p256::pkcs8::DecodePrivateKey;
use support::*;

fn state(json: &serde_json::Value) -> Arc<RelayState> {
    let config = runtime_config(&json.to_string());
    Arc::new(
        RelayState::new(config, Arc::new(SystemHttp), Arc::new(OpenSslRsaSigner)).expect("state"),
    )
}

fn registered(state: &RelayState, token: &str) -> String {
    let headers = [("Authorization", "Bearer register-secret-token")];
    let created = state.handle(&request(
        "POST",
        "/v1/register",
        &headers,
        register_body("apns", token),
    ));
    assert_eq!(created.status, 201);
    let body: serde_json::Value = serde_json::from_slice(&created.body).expect("json");
    body["endpoint"]
        .as_str()
        .expect("endpoint")
        .split("/v1/push/")
        .nth(1)
        .expect("token")
        .to_string()
}

fn push(state: &RelayState, token: &str) -> hutch_relay::Response {
    state.handle(&push_request(
        &format!("/v1/push/{token}"),
        "topic-hmac-123",
        ciphertext(),
    ))
}

#[test]
fn apns_carries_generic_fallback_alert_mutable_content_and_es256_token() {
    let apns_server = fake_provider(|_| (200, String::new()));
    let json = with_apns(base_config("http://relay.example"), &apns_server.url());
    let state = state(&json);
    let token = registered(
        &state,
        "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
    );
    let response = push(&state, &token);
    assert_eq!(response.status, 201);
    let requests = apns_server.take_requests();
    assert_eq!(requests.len(), 1);
    let sent = &requests[0];
    assert_eq!(sent.method, "POST");
    assert!(sent.path.starts_with("/3/device/"));
    assert_eq!(sent.header("apns-topic"), Some("com.hutch.pushproof"));
    assert_eq!(sent.header("apns-push-type"), Some("alert"));
    assert_eq!(sent.header("apns-priority"), Some("10"));
    assert_eq!(sent.header("apns-collapse-id"), Some("topic-hmac-123"));
    assert!(sent.header("apns-expiration").is_some());
    let auth = sent.header("authorization").expect("auth");
    let jwt = auth.strip_prefix("bearer ").expect("bearer");
    verify_es256(jwt);
    let body: serde_json::Value = serde_json::from_slice(&sent.body).expect("apns json");
    assert_eq!(body["aps"]["alert"]["body"], "New notification");
    assert_eq!(body["aps"]["mutable-content"], 1);
    assert_eq!(body["hutch"]["encoding"], "aes128gcm");
    assert_eq!(body["hutch"]["body"], URL_SAFE_NO_PAD.encode(ciphertext()));
    assert!(!sent.path.contains("New notification"));
    let metrics = String::from_utf8(
        state
            .handle(&request("GET", "/metrics", &[], Vec::new()))
            .body,
    )
    .expect("metrics");
    assert!(metrics.contains("hutch_relay_pushes_ok_total 1"));
    assert!(!metrics.contains("topic-hmac-123"));
    assert!(!metrics.contains("com.hutch.pushproof"));
}

fn verify_es256(jwt: &str) {
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    let header: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).expect("header"))
            .expect("header json");
    assert_eq!(header["alg"], "ES256");
    assert_eq!(header["kid"], "KEY1234567");
    let claims: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).expect("claims"))
            .expect("claims json");
    assert_eq!(claims["iss"], "TEAM123456");
    assert!(claims["iat"].as_u64().is_some());
    let signing = SigningKey::from_pkcs8_pem(apns_key()).expect("signing key");
    let verifying = VerifyingKey::from(&signing);
    let signature =
        Signature::from_slice(&URL_SAFE_NO_PAD.decode(parts[2]).expect("sig")).expect("signature");
    let input = format!("{}.{}", parts[0], parts[1]);
    verifying
        .verify(input.as_bytes(), &signature)
        .expect("valid signature");
}

#[test]
fn apns_maps_dead_token_to_gone_and_other_failures_to_bad_gateway() {
    let status = Arc::new(AtomicU16::new(410));
    let body = Arc::new(std::sync::Mutex::new(String::new()));
    let status_ref = Arc::clone(&status);
    let body_ref = Arc::clone(&body);
    let apns_server = fake_provider(move |_| {
        (
            status_ref.load(Ordering::SeqCst),
            body_ref.lock().expect("lock").clone(),
        )
    });
    let json = with_apns(base_config("http://relay.example"), &apns_server.url());
    let state = state(&json);
    let token = registered(
        &state,
        "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
    );
    assert_eq!(push(&state, &token).status, 410);
    status.store(400, Ordering::SeqCst);
    *body.lock().expect("lock") = r#"{"reason":"BadDeviceToken"}"#.to_string();
    assert_eq!(push(&state, &token).status, 410);
    *body.lock().expect("lock") = r#"{"reason":"BadTopic"}"#.to_string();
    assert_eq!(push(&state, &token).status, 502);
    status.store(503, Ordering::SeqCst);
    assert_eq!(push(&state, &token).status, 502);
}
