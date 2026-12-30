//! A fake internet for the directory providers: each provider's models list,
//! the public rate sheet and a chat endpoint, with every request recorded.

use std::sync::{Arc, Mutex};

use hutch_daemon::provider::http::{HttpRequest, HttpResponse, HttpTransport};
use hutch_daemon::provider::{CredentialStore, directory};
use hutch_daemon::setup::{
    SetupError, catalog, provider::ConnectOutcome, provider::connect_hosted,
};

use crate::support::{MemoryCredentials, TestDir, open_store};

pub struct FakeNet {
    pub models_url: String,
    pub models_body: String,
    pub sheet_body: String,
    pub requests: Mutex<Vec<HttpRequest>>,
}

impl FakeNet {
    pub fn new(models_url: &str, models_body: &str, sheet_body: &str) -> Arc<Self> {
        Arc::new(Self {
            models_url: models_url.to_string(),
            models_body: models_body.to_string(),
            sheet_body: sheet_body.to_string(),
            requests: Mutex::new(Vec::new()),
        })
    }

    pub fn sent_to(&self, url_part: &str) -> Vec<HttpRequest> {
        self.requests
            .lock()
            .expect("requests")
            .iter()
            .filter(|request| request.url.contains(url_part))
            .cloned()
            .collect()
    }
}

fn reply(status: u16, body: &str) -> Result<HttpResponse, String> {
    Ok(HttpResponse {
        status,
        body: body.to_string(),
    })
}

impl HttpTransport for FakeNet {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.requests
            .lock()
            .expect("requests")
            .push(request.clone());
        if request.url == directory::RATE_SHEET_URL {
            return reply(200, &self.sheet_body);
        }
        if request.url == self.models_url {
            return reply(200, &self.models_body);
        }
        if request.url.contains(":generateContent") {
            return reply(
                200,
                r#"{"responseId":"r1","modelVersion":"gemini-x","candidates":[{"finishReason":"STOP","content":{"parts":[{"text":"OK"}]}}],"usageMetadata":{"promptTokenCount":12,"candidatesTokenCount":1}}"#,
            );
        }
        if request.url.ends_with("/chat/completions") || request.url.ends_with("/messages") {
            return reply(
                200,
                r#"{"id":"gen-1","model":"m","choices":[{"message":{"role":"assistant","content":"OK"}}],"content":[{"type":"text","text":"OK"}],"usage":{"prompt_tokens":12,"completion_tokens":1,"input_tokens":12,"output_tokens":1}}"#,
            );
        }
        reply(404, "{}")
    }
}

pub fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

pub struct Connected {
    pub dir: TestDir,
    pub result: Result<ConnectOutcome, SetupError>,
    pub credentials: Arc<MemoryCredentials>,
}

pub fn connect(provider: &str, model: Option<&str>, key: &str, net: &Arc<FakeNet>) -> Connected {
    let dir = TestDir::new(&format!("provider-keys-{provider}"));
    let app_data = dir.app_data();
    std::fs::create_dir_all(app_data.join("transcript")).expect("transcript dir");
    let store = open_store(&app_data);
    let credentials = Arc::new(MemoryCredentials::new());
    let profile = catalog::hosted(provider).expect("profile");
    let result = connect_hosted(
        &app_data,
        store,
        profile,
        key,
        model,
        Arc::clone(net) as Arc<dyn HttpTransport>,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
    );
    Connected {
        dir,
        result,
        credentials,
    }
}
