use std::sync::{Arc, Mutex};

use crate::json::Json;
use crate::provider::credentials::{CredentialStore, SecretAction, SecretReply, SecretRequest};
use crate::provider::http::{HttpRequest, HttpResponse, HttpTransport};
use crate::websearch::WebSearchInput;
use crate::websearch::providers::{self, SearchConfig};

use super::execute;

struct SearchCredentials;

impl CredentialStore for SearchCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        match request.action() {
            SecretAction::Resolve => Ok(SecretReply::Value("secret-key-123".to_string())),
            SecretAction::Present => Ok(SecretReply::Present(true)),
            SecretAction::Store => Ok(SecretReply::Stored),
            SecretAction::Remove => Ok(SecretReply::Removed(true)),
        }
    }
}

struct FakeTransport {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
    requests: Arc<Mutex<Vec<(String, HttpRequest)>>>,
}

impl HttpTransport for FakeTransport {
    fn send(&self, _request: &HttpRequest) -> Result<HttpResponse, String> {
        Ok(HttpResponse {
            status: self.status,
            body: self.body.clone(),
        })
    }

    fn send_with_headers(
        &self,
        request: &HttpRequest,
    ) -> Result<(HttpResponse, Vec<(String, String)>), String> {
        self.requests
            .lock()
            .expect("requests")
            .push((self.body.clone(), request.clone()));
        Ok((
            HttpResponse {
                status: self.status,
                body: self.body.clone(),
            },
            self.headers.clone(),
        ))
    }
}

fn temp_app(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hutch-search-backend-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("app dir");
    dir
}

type FakeResult = (FakeTransport, Arc<Mutex<Vec<(String, HttpRequest)>>>);

fn fake(status: u16, headers: Vec<(&str, &str)>, body: Json) -> FakeResult {
    let requests = Arc::new(Mutex::new(Vec::new()));
    (
        FakeTransport {
            status,
            headers: headers
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            body: body.to_string(),
            requests: Arc::clone(&requests),
        },
        requests,
    )
}

fn run(
    provider: &str,
    transport: &FakeTransport,
    input: WebSearchInput,
    extra: Vec<(&str, Json)>,
) -> Result<crate::websearch::response::SearchReport, super::SearchBackendError> {
    let app = temp_app(provider);
    let mut config_fields = vec![
        ("schema_version", Json::string(providers::SCHEMA_VERSION)),
        ("provider", Json::string(provider)),
        (
            "credential_ref",
            Json::string(format!("keychain:hutch/{provider}")),
        ),
    ];
    config_fields.extend(extra);
    let config = SearchConfig::from_json(&Json::object(config_fields)).expect("config");
    let definition = providers::find(provider).expect("definition");
    let result = execute(
        &app,
        &config,
        definition,
        &SearchCredentials,
        transport,
        &input,
        5,
    );
    let _ = std::fs::remove_dir_all(&app);
    result
}

fn input(query: &str, freshness: Option<&str>, depth: Option<&str>) -> WebSearchInput {
    WebSearchInput {
        query: query.to_string(),
        max_results: 5,
        freshness: freshness.map(str::to_string),
        depth: depth.map(str::to_string),
    }
}

#[test]
fn search_provider_config_validates_controls_and_unknown_providers() {
    let base = |extra: Vec<(&str, Json)>| {
        let mut fields = vec![
            ("schema_version", Json::string(providers::SCHEMA_VERSION)),
            ("provider", Json::string("brave")),
        ];
        fields.extend(extra);
        SearchConfig::from_json(&Json::object(fields))
    };
    assert!(base(vec![("freshness", Json::string("pd"))]).is_ok());
    assert!(base(vec![("freshness", Json::string("forever"))]).is_err());
    assert!(
        base(vec![(
            "credential_ref",
            Json::string("keychain:hutch/openai")
        )])
        .is_err()
    );
    let slot = providers::default_credential_ref("brave");
    assert!(base(vec![("credential_ref", Json::string(&slot))]).is_ok());
    assert!(base(vec![("depth", Json::string("deep"))]).is_err());
    assert!(
        SearchConfig::from_json(&Json::object(vec![
            ("schema_version", Json::string(providers::SCHEMA_VERSION)),
            ("provider", Json::string("unknown")),
        ]))
        .is_err()
    );
    let openrouter = SearchConfig::from_json(&Json::object(vec![
        ("schema_version", Json::string(providers::SCHEMA_VERSION)),
        ("provider", Json::string("openrouter")),
        ("freshness", Json::string("pd")),
    ]));
    assert!(
        openrouter.is_err(),
        "OpenRouter hosted search has no freshness control"
    );
    let exa = providers::find("exa").expect("exa");
    assert!(exa.supports_depth && exa.supports_freshness && exa.supports_timestamps);
    let brave = providers::find("brave").expect("brave");
    assert!(
        !brave.supports_depth,
        "never advertise unsupported controls"
    );
}

#[test]
fn brave_results_normalize_citations_timestamps_and_request_parameters() {
    let (transport, requests) = fake(
        200,
        vec![],
        Json::object(vec![(
            "web",
            Json::object(vec![(
                "results",
                Json::Array(vec![Json::object(vec![
                    ("title", Json::string("Example result")),
                    ("url", Json::string("https://example.com/a")),
                    ("description", Json::string("A useful snippet")),
                    ("page_age", Json::string("2026-12-28T10:00:00Z")),
                    (
                        "profile",
                        Json::object(vec![("name", Json::string("Example"))]),
                    ),
                ])]),
            )]),
        )]),
    );
    let report = run(
        "brave",
        &transport,
        input("rust search", Some("pw"), None),
        vec![],
    )
    .expect("brave report");
    assert_eq!(report.provider, "brave");
    assert_eq!(report.results.len(), 1);
    let result = &report.results[0];
    assert_eq!(result.url, "https://example.com/a");
    assert_eq!(result.title, "Example result");
    assert_eq!(result.published_at.as_deref(), Some("2026-12-28T10:00:00Z"));
    assert_eq!(result.source.as_deref(), Some("Example"));
    assert!(!report.pricing_available);
    assert_eq!(report.search_cost_usd, None);
    let (_, request) = &requests.lock().expect("requests")[0];
    assert!(
        request
            .url
            .starts_with("https://api.search.brave.com/res/v1/web/search?")
    );
    assert!(request.url.contains("freshness=pw"), "{}", request.url);
    assert!(
        request
            .headers
            .iter()
            .any(|(name, value)| name == "X-Subscription-Token" && value == "secret-key-123")
    );
    assert!(request.url.contains("count=5"));
}

#[test]
fn exa_reports_cost_and_maps_depth_and_freshness() {
    let (transport, requests) = fake(
        200,
        vec![],
        Json::object(vec![
            ("answer", Json::string("Exa answer")),
            (
                "costDollars",
                Json::object(vec![("total", Json::from(0.01))]),
            ),
            (
                "results",
                Json::Array(vec![Json::object(vec![
                    ("title", Json::string("Exa hit")),
                    ("url", Json::string("https://example.org/b")),
                    ("publishedDate", Json::string("2026-12-20")),
                    ("author", Json::string("Ada")),
                    (
                        "highlights",
                        Json::Array(vec![Json::string("highlight text")]),
                    ),
                    ("score", Json::from(0.91)),
                ])]),
            ),
        ]),
    );
    let report = run(
        "exa",
        &transport,
        input("vector db", Some("pd"), Some("deep")),
        vec![],
    )
    .expect("exa report");
    assert_eq!(report.answer, "Exa answer");
    assert!(report.pricing_available);
    assert_eq!(report.search_cost_usd, Some(0.01));
    assert_eq!(
        report.results[0].published_at.as_deref(),
        Some("2026-12-20")
    );
    assert_eq!(report.results[0].author.as_deref(), Some("Ada"));
    assert_eq!(report.results[0].snippet, "highlight text");
    let (_, request) = &requests.lock().expect("requests")[0];
    assert_eq!(request.url, "https://api.exa.ai/search");
    assert!(
        request
            .headers
            .iter()
            .any(|(name, value)| name == "x-api-key" && value == "secret-key-123")
    );
    let body = crate::json::parse(request.body.as_deref().unwrap_or("{}")).expect("body");
    assert_eq!(body.get("type").and_then(Json::as_str), Some("neural"));
    assert!(
        body.get("startPublishedDate")
            .and_then(Json::as_str)
            .is_some()
    );
    assert_eq!(body.get("numResults").and_then(Json::as_u64), Some(5));
}

#[test]
fn tavily_reports_invalid_request_and_rate_limit_errors_with_retry_after() {
    let (transport, _) = fake(
        429,
        vec![("Retry-After", "7")],
        Json::object(vec![(
            "error",
            Json::string("rate limited key secret-key-123"),
        )]),
    );
    let err = run("tavily", &transport, input("q", None, Some("deep")), vec![])
        .expect_err("rate limited");
    assert_eq!(err.code, "search_rate_limited");
    assert_eq!(err.retry_after_s, Some(7));
    assert!(err.retryable);
    assert!(!err.message.contains("secret-key-123"), "{}", err.message);
    assert!(err.message().contains("retry after 7s"));

    let (transport, _) = fake(
        401,
        vec![],
        Json::object(vec![("error", Json::string("bad key"))]),
    );
    let err = run("tavily", &transport, input("q", None, None), vec![]).expect_err("auth");
    assert_eq!(err.code, "search_auth_failed");
    assert!(!err.retryable);
}

#[test]
fn tavily_request_maps_freshness_days_and_depth_advanced() {
    let (transport, requests) = fake(
        200,
        vec![],
        Json::object(vec![(
            "results",
            Json::Array(vec![Json::object(vec![
                ("title", Json::string("Tavily hit")),
                ("url", Json::string("https://example.net/c")),
                ("content", Json::string("content")),
                ("published_date", Json::string("2026-12-01")),
                ("score", Json::from(0.5)),
            ])]),
        )]),
    );
    let report = run(
        "tavily",
        &transport,
        input("weekly news", Some("pw"), Some("deep")),
        vec![],
    )
    .expect("tavily report");
    assert_eq!(
        report.results[0].published_at.as_deref(),
        Some("2026-12-01")
    );
    let (_, request) = &requests.lock().expect("requests")[0];
    assert_eq!(request.url, "https://api.tavily.com/search");
    let body = crate::json::parse(request.body.as_deref().unwrap_or("{}")).expect("body");
    assert_eq!(
        body.get("search_depth").and_then(Json::as_str),
        Some("advanced")
    );
    assert_eq!(body.get("days").and_then(Json::as_u64), Some(7));
    assert_eq!(body.get("max_results").and_then(Json::as_u64), Some(5));
    assert!(
        request
            .headers
            .iter()
            .any(|(name, value)| name == "Authorization" && value == "Bearer secret-key-123")
    );
}

#[test]
fn missing_provider_key_fails_closed() {
    struct Missing;
    impl CredentialStore for Missing {
        fn execute(&self, _request: SecretRequest) -> Result<SecretReply, String> {
            Err("keychain item not found".to_string())
        }
    }
    let app = temp_app("missing");
    let config = SearchConfig::from_json(&Json::object(vec![
        ("schema_version", Json::string(providers::SCHEMA_VERSION)),
        ("provider", Json::string("brave")),
    ]))
    .expect("config");
    let definition = providers::find("brave").expect("brave");
    let transport = FakeTransport {
        status: 200,
        headers: Vec::new(),
        body: "{}".to_string(),
        requests: Arc::new(Mutex::new(Vec::new())),
    };
    let err = execute(
        &app,
        &config,
        definition,
        &Missing,
        &transport,
        &input("q", None, None),
        5,
    )
    .expect_err("missing key");
    assert_eq!(err.code, "search_key_missing");
    let _ = std::fs::remove_dir_all(&app);
}
