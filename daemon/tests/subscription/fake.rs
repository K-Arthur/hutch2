//! A fake OpenAI sign-in server and API, plus the browser's return trip to
//! Hutch's loopback callback. ID tokens are the signed fixtures; their
//! private key was discarded after signing.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::SystemHttp;
use hutch_daemon::subscription::callback::Phase;
use hutch_daemon::subscription::config::{Deps, Endpoints, Entropy};
use hutch_daemon::subscription::encoding::parse_query;
use hutch_daemon::subscription::flow::SignInFlow;

use crate::support::{MemoryCredentials, MockRequest, MockResponse, MockServer};

pub const CLIENT: &str = "oaiapp_test_client";
pub const PLAN_SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

pub fn fixtures() -> Json {
    json::parse(include_str!("../fixtures/subscription/id_tokens.json")).expect("fixtures")
}

pub fn id_token(name: &str) -> String {
    fixtures()
        .get(name)
        .and_then(Json::as_str)
        .expect("fixture token")
        .to_string()
}

/// Fixed values so the signed fixtures' nonce (`test-nonce`) matches.
pub struct FixedEntropy;

impl Entropy for FixedEntropy {
    fn value(&self, purpose: &str) -> Result<String, String> {
        Ok(format!("test-{purpose}"))
    }
}

pub fn form(request: &MockRequest) -> Vec<(String, String)> {
    parse_query(&request.body).expect("form body")
}

pub fn field<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn grant(access: &str, refresh: &str, token: &str, expires_in: u64) -> MockResponse {
    MockResponse::json(Json::object(vec![
        ("access_token", Json::string(access)),
        ("refresh_token", Json::string(refresh)),
        ("id_token", Json::string(token)),
        ("token_type", Json::string("Bearer")),
        ("expires_in", Json::from(expires_in)),
        ("scope", Json::string(PLAN_SCOPES)),
    ]))
}

fn token_endpoint(request: &MockRequest) -> MockResponse {
    let pairs = form(request);
    match (
        field(&pairs, "grant_type"),
        field(&pairs, "code"),
        field(&pairs, "refresh_token"),
    ) {
        (Some("authorization_code"), Some("code-wrong-nonce"), _) => {
            grant("access-1", "refresh-1", &id_token("wrong_nonce"), 3600)
        }
        (Some("authorization_code"), Some("code-other"), _) => {
            grant("access-1", "refresh-1", &id_token("other_identity"), 3600)
        }
        (Some("authorization_code"), Some("code-short"), _) => {
            grant("access-1", "refresh-1", &id_token("valid"), 60)
        }
        (Some("authorization_code"), Some(_), _) => {
            grant("access-1", "refresh-1", &id_token("valid"), 3600)
        }
        (Some("refresh_token"), _, Some("refresh-1")) => {
            grant("access-2", "refresh-2", &id_token("valid"), 3600)
        }
        (Some("refresh_token"), _, _) => MockResponse::status(
            400,
            Json::object(vec![("error", Json::string("refresh_token_reused"))]),
        ),
        _ => MockResponse::status(400, Json::object(vec![("error", Json::string("bad"))])),
    }
}

pub fn openai(base: Arc<std::sync::OnceLock<String>>) -> MockServer {
    MockServer::start(Arc::new(move |request| {
        let url = base.get().cloned().unwrap_or_default();
        match request.path.split('?').next().unwrap_or("") {
            "/.well-known/openid-configuration" => MockResponse::json(Json::object(vec![
                ("issuer", Json::string("https://auth.openai.com")),
                ("jwks_uri", Json::string(format!("{url}/jwks"))),
                ("revocation_endpoint", Json::string(format!("{url}/revoke"))),
            ])),
            "/jwks" => MockResponse::json(fixtures().get("jwks").cloned().expect("jwks")),
            "/token" => token_endpoint(request),
            "/revoke" => MockResponse {
                status: 200,
                body: String::new(),
            },
            "/v1/models" => MockResponse::json(json::parse(
                r#"{"models":[{"slug":"gpt-test","display_name":"GPT Test","visibility":"list"},{"slug":"hidden","visibility":"hide"}]}"#,
            ).expect("models")),
            "/v1/responses" => MockResponse {
                status: 200,
                body: "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"ready\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{}}\n\n".to_string(),
            },
            _ => MockResponse::status(404, Json::object(vec![("error", Json::string("not_found"))])),
        }
    }))
}

pub struct World {
    pub server: MockServer,
    pub deps: Deps,
    pub credentials: Arc<MemoryCredentials>,
    pub dir: crate::support::TestDir,
}

impl World {
    pub fn new(name: &str) -> Self {
        let base = Arc::new(std::sync::OnceLock::new());
        let server = openai(Arc::clone(&base));
        base.set(server.url().to_string()).expect("base once");
        let url = server.url().to_string();
        let credentials = Arc::new(MemoryCredentials::new());
        let deps = Deps {
            endpoints: Endpoints {
                issuer: "https://auth.openai.com".to_string(),
                discovery: format!("{url}/.well-known/openid-configuration"),
                authorize: "https://auth.openai.com/api/accounts/authorize".to_string(),
                token: format!("{url}/token"),
                api_base: format!("{url}/v1"),
            },
            transport: Arc::new(SystemHttp),
            credentials: credentials.clone(),
            entropy: Arc::new(FixedEntropy),
            preferred_port: 0,
            plan_bases: Vec::new(),
        };
        let dir = crate::support::TestDir::new(name);
        std::fs::create_dir_all(dir.app_data()).expect("app data");
        Self {
            server,
            deps,
            credentials,
            dir,
        }
    }

    pub fn app_data(&self) -> PathBuf {
        self.dir.app_data()
    }

    pub fn record(&self) -> String {
        std::fs::read_to_string(record_path(&self.app_data())).expect("record")
    }
}

pub fn record_path(app_data: &Path) -> PathBuf {
    app_data.join("subscriptions").join("chatgpt.json")
}

/// What the browser does when the sign-in server sends it back to Hutch.
pub fn browser_return(redirect_uri: &str, query: &str) -> (u16, String) {
    let rest = redirect_uri.strip_prefix("http://").expect("loopback uri");
    let (authority, path) = rest.split_once('/').expect("path");
    let mut stream = TcpStream::connect(authority).expect("connect callback");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    write!(
        stream,
        "GET /{path}?{query} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n"
    )
    .expect("write");
    let mut text = String::new();
    stream.read_to_string(&mut text).expect("read");
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("status");
    (status, text)
}

pub fn settle(flow: &SignInFlow) -> Phase {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let phase = flow.view().expect("attempt").phase;
        if !phase.is_open() || Instant::now() > deadline {
            return phase;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
