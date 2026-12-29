#![allow(dead_code)]
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hutch_accounts::http::{Request, Response, ServerHandle};
use hutch_accounts::server::{AccountService, Config};

pub struct TestClient {
    pub port: u16,
}

impl TestClient {
    pub fn call(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> (u16, String) {
        raw_call(self.port, method, path, headers, body)
    }

    pub fn json(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&str>,
    ) -> (u16, serde_json::Value) {
        let auth = token.map(|value| format!("Bearer {value}"));
        let mut headers = vec![("Content-Type", "application/json")];
        if let Some(auth) = &auth {
            headers.push(("Authorization", auth.as_str()));
        }
        let (status, text) = self.call(method, path, &headers, body.unwrap_or(""));
        let value =
            serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({"raw": text}));
        (status, value)
    }
}

pub fn raw_call(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .expect("status");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

pub fn temp_dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hutch-accounts-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&path).expect("temp dir");
    path
}

pub struct FakeStripe {
    pub handle: ServerHandle,
    pub requests: Arc<Mutex<Vec<Request>>>,
    pub port: u16,
}

impl FakeStripe {
    pub fn start() -> Self {
        let requests: Arc<Mutex<Vec<Request>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let handler = Arc::new(move |request: &Request| {
            captured.lock().expect("lock").push(request.clone());
            if request.method == "POST" && request.path == "/v1/checkout/sessions" {
                return Response::json(
                    200,
                    serde_json::json!({
                        "id": "cs_test_123",
                        "url": "http://127.0.0.1/stripe-checkout/cs_test_123"
                    })
                    .to_string(),
                );
            }
            if request.method == "GET" && request.path.starts_with("/v1/subscriptions/") {
                return Response::json(200, r#"{"current_period_end": 1893456000}"#.to_string());
            }
            Response::json(404, r#"{"error":{"message":"not found"}}"#.to_string())
        });
        let handle = hutch_accounts::http::serve("127.0.0.1:0", handler).expect("fake stripe");
        let port = handle.addr().port();
        Self {
            handle,
            requests,
            port,
        }
    }
}

pub struct TestService {
    pub handle: ServerHandle,
    pub client: TestClient,
    pub data_file: PathBuf,
}

impl TestService {
    pub fn start(name: &str, stripe: Option<&FakeStripe>) -> Self {
        Self::start_with_clock(name, stripe, None)
    }

    pub fn start_with_clock(
        name: &str,
        stripe: Option<&FakeStripe>,
        clock_file: Option<PathBuf>,
    ) -> Self {
        let dir = temp_dir(name);
        let data_file = dir.join("accounts.json");
        let config = Config {
            listen: "127.0.0.1:0".to_string(),
            data_file: data_file.clone(),
            stripe_api_base: stripe.map(|s| format!("http://127.0.0.1:{}", s.port)),
            stripe_secret: stripe.map(|_| "sk_test_scripted".to_string()),
            stripe_webhook_secret: stripe.map(|_| "whsec_scripted".to_string()),
            clock_file,
            ..Config::default()
        };
        let (handle, _service) = hutch_accounts::serve(config).expect("accounts serve");
        let port = handle.addr().port();
        Self {
            handle,
            client: TestClient { port },
            data_file,
        }
    }

    pub fn create_account(&self, email: &str) -> (String, String, String) {
        let (status, value) = self.client.json(
            "POST",
            "/v1/accounts",
            None,
            Some(&serde_json::json!({"email": email}).to_string()),
        );
        assert_eq!(status, 201, "{value}");
        (
            value["account_id"].as_str().expect("id").to_string(),
            value["token"].as_str().expect("token").to_string(),
            value["referral_code"].as_str().expect("ref").to_string(),
        )
    }
}

pub fn send_webhook(
    client: &TestClient,
    secret: &str,
    event: &serde_json::Value,
) -> (u16, serde_json::Value) {
    send_webhook_at(client, secret, event, hutch_accounts::now_unix())
}

pub fn send_webhook_at(
    client: &TestClient,
    secret: &str,
    event: &serde_json::Value,
    now: u64,
) -> (u16, serde_json::Value) {
    let payload = event.to_string();
    let signature = hutch_accounts::stripe::sign_webhook(secret, now, payload.as_bytes());
    let (status, body) = raw_call(
        client.port,
        "POST",
        "/v1/stripe/webhook",
        &[
            ("Content-Type", "application/json"),
            ("Stripe-Signature", signature.as_str()),
        ],
        &payload,
    );
    let value = serde_json::from_str(&body).unwrap_or_else(|_| serde_json::json!({"raw": body}));
    (status, value)
}

pub fn entitlement(client: &TestClient, account_id: &str, token: &str) -> serde_json::Value {
    let (status, value) = client.json(
        "GET",
        &format!("/v1/accounts/{account_id}/entitlement"),
        Some(token),
        None,
    );
    assert_eq!(status, 200, "{value}");
    value["entitlement"].clone()
}

pub fn check_page(client: &TestClient) -> String {
    let (status, html) = client.call("GET", "/checkout", &[], "");
    assert_eq!(status, 200);
    html
}

#[allow(dead_code)]
pub fn _unused(_: &AccountService) {}
