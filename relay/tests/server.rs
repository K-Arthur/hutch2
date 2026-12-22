mod support;

use std::sync::Arc;

use hutch_relay::client::SystemHttp;
use hutch_relay::jwt::OpenSslRsaSigner;
use hutch_relay::server::RelayState;
use support::*;

fn state(json: &serde_json::Value) -> Arc<RelayState> {
    let config = runtime_config(&json.to_string());
    Arc::new(
        RelayState::new(config, Arc::new(SystemHttp), Arc::new(OpenSslRsaSigner))
            .expect("relay state"),
    )
}

fn assert_health_and_metrics(state: &RelayState) {
    for path in ["/healthz", "/readyz"] {
        assert_eq!(
            state.handle(&request("GET", path, &[], Vec::new())).status,
            200
        );
    }
    assert_eq!(
        state
            .handle(&request("GET", "/missing", &[], Vec::new()))
            .status,
        404
    );
    assert_eq!(
        state
            .handle(&request(
                "POST",
                "/v1/register",
                &[],
                register_body("fcm", "token-1234")
            ))
            .status,
        401
    );
}

fn assert_registered(state: &RelayState) {
    let headers = [("Authorization", "Bearer register-secret-token")];
    let created = state.handle(&request(
        "POST",
        "/v1/register",
        &headers,
        register_body("fcm", "token-1234"),
    ));
    assert_eq!(created.status, 201);
    let body: serde_json::Value = serde_json::from_slice(&created.body).expect("json");
    let endpoint = body["endpoint"].as_str().expect("endpoint");
    assert!(endpoint.starts_with("http://relay.example/v1/push/v1.k1."));
    assert!(!endpoint.contains("token-1234"));
    assert!(!endpoint.contains("com.hutch.pushproof"));
    assert_eq!(body["key_id"], "k1");
    let metrics = state.handle(&request("GET", "/metrics", &[], Vec::new()));
    let text = String::from_utf8(metrics.body).expect("metrics");
    assert!(text.contains("hutch_relay_registrations_total 1"));
    assert!(!text.contains("token-1234"));
    assert!(!text.contains("sub-0123456789abcdef"));
    assert!(!text.contains("/v1/"));
}

#[test]
fn liveness_readiness_metrics_and_register_require_auth_and_leave_no_files() {
    let dir = std::env::temp_dir().join(format!("hutch-relay-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("config.json");
    let json = with_fcm(
        base_config("http://relay.example"),
        "http://127.0.0.1:9",
        "http://127.0.0.1:9/token",
    );
    std::fs::write(&path, json.to_string()).expect("write config");
    let config = hutch_relay::Config::load(&path).expect("load config");
    let state =
        RelayState::new(config, Arc::new(SystemHttp), Arc::new(OpenSslRsaSigner)).expect("state");
    assert_health_and_metrics(&state);
    assert_registered(&state);
    let entries: Vec<_> = std::fs::read_dir(&dir).expect("dir").collect();
    assert_eq!(entries.len(), 1, "relay must not create files");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn registration_rejects_mismatched_provider_and_bad_bodies() {
    let json = with_fcm(
        base_config("http://relay.example"),
        "http://127.0.0.1:9",
        "http://127.0.0.1:9/token",
    );
    let state = state(&json);
    let headers = [("Authorization", "Bearer register-secret-token")];
    let apns = state.handle(&request(
        "POST",
        "/v1/register",
        &headers,
        register_body("apns", "token-1234"),
    ));
    assert_eq!(apns.status, 400);
    let bad = state.handle(&request(
        "POST",
        "/v1/register",
        &headers,
        b"{\"x\":1}".to_vec(),
    ));
    assert_eq!(bad.status, 400);
    let wrong = state.handle(&request(
        "POST",
        "/v1/register",
        &[("Authorization", "Bearer wrong")],
        register_body("fcm", "token-1234"),
    ));
    assert_eq!(wrong.status, 401);
}
