use std::sync::{Arc, Mutex};

use hutch_daemon::provider::http::{HttpRequest, HttpResponse, HttpTransport};

const TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
const FCM_PREFIX: &str = "https://fcm.googleapis.com/v1/projects/hutch-test/messages:send";

pub struct FakeTransport {
    requests: Mutex<Vec<HttpRequest>>,
}

impl FakeTransport {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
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
        Err(format!(
            "unexpected transport url in push proof test: {}",
            request.url
        ))
    }
}
