#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use hutch_relay::config::{Config, RuntimeConfig};
use hutch_relay::http::{Request, Response, ServerHandle, serve};

pub struct FakeProvider {
    pub server: ServerHandle,
    pub requests: Arc<Mutex<Vec<Request>>>,
}

impl FakeProvider {
    pub fn url(&self) -> String {
        format!("http://{}", self.server.addr())
    }

    pub fn take_requests(&self) -> Vec<Request> {
        self.requests.lock().expect("lock").clone()
    }

    pub fn count(&self) -> usize {
        self.requests.lock().expect("lock").len()
    }
}

pub fn fake_provider(
    responder: impl Fn(&Request) -> (u16, String) + Send + Sync + 'static,
) -> FakeProvider {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&requests);
    let handler = Arc::new(move |request: &Request| {
        sink.lock().expect("lock").push(request.clone());
        let (status, body) = responder(request);
        Response::text(status, body)
    });
    let server = serve("127.0.0.1:0", handler).expect("fake provider");
    FakeProvider { server, requests }
}

pub fn seal_key() -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([9u8; 32])
}

pub fn runtime_config(json: &str) -> RuntimeConfig {
    let config: Config = serde_json::from_str(json).expect("config json");
    config.resolve().expect("config resolves")
}

pub fn base_config(public_base: &str) -> serde_json::Value {
    serde_json::json!({
        "listen": "127.0.0.1:0",
        "public_base_url": public_base,
        "registration_token": "register-secret-token",
        "seal_keys": [{"id": "k1", "key": seal_key()}],
        "active_seal_key": "k1",
        "rate_limit_per_minute": 60
    })
}

pub fn with_fcm(mut config: serde_json::Value, base: &str, token_uri: &str) -> serde_json::Value {
    config["fcm"] = serde_json::json!({
        "project_id": "hutch-test",
        "app": "com.hutch.pushproof",
        "environment": "prod",
        "service_account": service_account(),
        "token_uri": token_uri,
        "base_url": format!("{base}/v1/projects")
    });
    config
}

pub fn with_apns(mut config: serde_json::Value, base: &str) -> serde_json::Value {
    config["apns"] = serde_json::json!({
        "app": "com.hutch.pushproof",
        "environment": "prod",
        "team_id": "TEAM123456",
        "key_id": "KEY1234567",
        "private_key": apns_key(),
        "base_url": base
    });
    config
}

pub fn service_account() -> String {
    serde_json::json!({
        "project_id": "hutch-test",
        "client_email": "push@hutch-test.iam.gserviceaccount.com",
        "private_key": "-----BEGIN PRIVATE KEY-----\nfake\n-----END PRIVATE KEY-----",
        "token_uri": "https://oauth2.googleapis.com/token"
    })
    .to_string()
}

pub fn apns_key() -> &'static str {
    "-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgOwbiODOL14QHTj8H\nB1exrS2f2Ddh82kS94Z/u8ofhLShRANCAAQMy3pwCvTGy5L8pEshFOB6RgMpXycN\nfZ4A+wR0QZgAZFZ+vdiKLucullwHNuLvziJWpGdaO0uZTLwR6roYf2pe\n-----END PRIVATE KEY-----\n"
}

pub fn request(method: &str, path: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Request {
    Request {
        method: method.to_string(),
        path: path.to_string(),
        headers: headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
        body,
    }
}

pub fn register_body(provider: &str, token: &str) -> Vec<u8> {
    serde_json::json!({
        "provider": provider,
        "app": "com.hutch.pushproof",
        "environment": "prod",
        "subscription_id": "sub-0123456789abcdef",
        "device_token": token,
    })
    .to_string()
    .into_bytes()
}

pub fn push_request(path: &str, topic: &str, body: Vec<u8>) -> Request {
    Request {
        method: "POST".to_string(),
        path: path.to_string(),
        headers: vec![
            ("Content-Encoding".to_string(), "aes128gcm".to_string()),
            ("TTL".to_string(), "600".to_string()),
            ("Topic".to_string(), topic.to_string()),
            ("Urgency".to_string(), "high".to_string()),
        ],
        body,
    }
}

pub fn ciphertext() -> Vec<u8> {
    vec![0xab; 200]
}
