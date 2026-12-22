use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use hutch_daemon::provider::http::{BinaryHttpRequest, HttpRequest, HttpResponse, HttpTransport};

const TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
const FCM_PREFIX: &str = "https://fcm.googleapis.com/v1/projects/hutch-test/messages:send";
const RELAY_REGISTER: &str = "http://relay.test/v1/register";
const RELAY_ENDPOINT: &str = "http://relay.test/v1/push/v1.k1.sealed-test-endpoint";

pub struct FakeTransport {
    requests: Mutex<Vec<HttpRequest>>,
    binary: Mutex<Vec<BinaryHttpRequest>>,
    relay_status: AtomicU16,
}

impl FakeTransport {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            binary: Mutex::new(Vec::new()),
            relay_status: AtomicU16::new(201),
        })
    }

    pub fn requests(&self) -> Vec<HttpRequest> {
        self.requests.lock().expect("lock").clone()
    }

    pub fn fcm_requests(&self) -> Vec<HttpRequest> {
        self.requests()
            .into_iter()
            .filter(|request| request.url == FCM_PREFIX)
            .collect()
    }

    pub fn fcm_count(&self) -> usize {
        self.fcm_requests().len()
    }

    pub fn token_count(&self) -> usize {
        self.requests()
            .into_iter()
            .filter(|request| request.url == TOKEN_URI)
            .count()
    }

    pub fn relay_register_requests(&self) -> Vec<HttpRequest> {
        self.requests()
            .into_iter()
            .filter(|request| request.url == RELAY_REGISTER)
            .collect()
    }

    pub fn relay_pushes(&self) -> Vec<BinaryHttpRequest> {
        self.binary.lock().expect("lock").clone()
    }

    pub fn set_relay_push_status(&self, status: u16) {
        self.relay_status.store(status, Ordering::SeqCst);
    }
}

impl HttpTransport for FakeTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.requests.lock().expect("lock").push(request.clone());
        if request.url == TOKEN_URI {
            return Ok(HttpResponse {
                status: 200,
                body: r#"{"access_token":"test-access-token","expires_in":3600}"#.to_string(),
            });
        }
        if request.url == FCM_PREFIX {
            return Ok(HttpResponse {
                status: 200,
                body: r#"{"name":"projects/hutch-test/messages/1"}"#.to_string(),
            });
        }
        if request.url == RELAY_REGISTER {
            let body = format!(
                r#"{{"endpoint":"{RELAY_ENDPOINT}","key_id":"k1","issued_at":1767225600}}"#
            );
            return Ok(HttpResponse { status: 201, body });
        }
        Err(format!(
            "unexpected transport url in push proof test: {}",
            request.url
        ))
    }

    fn send_bytes(&self, request: &BinaryHttpRequest) -> Result<HttpResponse, String> {
        if !request.url.starts_with("http://relay.test/v1/push/") {
            return Err(format!(
                "unexpected relay url in push proof test: {}",
                request.url
            ));
        }
        self.binary.lock().expect("lock").push(request.clone());
        Ok(HttpResponse {
            status: self.relay_status.load(Ordering::SeqCst),
            body: String::new(),
        })
    }
}
