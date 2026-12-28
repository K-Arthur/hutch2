#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::http::{HttpRequest, HttpTransport, SystemHttp};
use hutch_daemon::provider::proxy::{ProxyAttribution, ProxyServer};
use hutch_daemon::provider::types::{ProviderKind, Tier};
use hutch_daemon::provider::{write_provider_record, write_router_config};
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::supervisor::paths;

pub use crate::history::{body_with, long_history};
use crate::provider_support::*;
use crate::support::TestDir;

pub struct Fixture {
    pub _dir: TestDir,
    pub app_data: PathBuf,
    pub store: Arc<Store>,
    pub server: MockServer,
    pub credentials: Arc<MemoryCredentials>,
    pub attribution: Arc<ProxyAttribution>,
    pub proxy: ProxyServer,
}

pub fn fixture(
    name: &str,
    context_length: u32,
    limit: Option<usize>,
    summary: &'static str,
) -> Fixture {
    let server = mock_server(limit, summary);
    fixture_with_server(name, context_length, server)
}

pub fn fixture_with_server(name: &str, context_length: u32, server: MockServer) -> Fixture {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    write_fixture_config(&app_data, context_length, &server);
    let store = Arc::new(Store::open(paths::transcript_path(&app_data)).expect("store"));
    let credentials = Arc::new(MemoryCredentials::new().with("env:CONTEXT_TEST", "test-secret"));
    let attribution = Arc::new(ProxyAttribution::new());
    let proxy = ProxyServer::start(
        app_data.clone(),
        Arc::clone(&store),
        Arc::new(SystemHttp),
        credentials.clone(),
        Arc::clone(&attribution),
        None,
    )
    .expect("proxy");
    Fixture {
        _dir: dir,
        app_data,
        store,
        server,
        credentials,
        attribution,
        proxy,
    }
}

fn write_fixture_config(app_data: &Path, context_length: u32, server: &MockServer) {
    let provider = provider_record(
        "test",
        ProviderKind::OpenAi,
        &format!("{}/v1", server.url()),
        "env:CONTEXT_TEST",
        vec![
            model(
                "cloud-model",
                Tier::Balanced,
                context_length,
                0.000001,
                0.000002,
                &["tools"],
                &["openai_functions"],
            ),
            model(
                "cheap-model",
                Tier::Cheap,
                context_length,
                0.0000005,
                0.000001,
                &["tools"],
                &["openai_functions"],
            ),
        ],
    );
    write_provider_record(app_data, &provider).expect("provider");
    write_router_config(
        app_data,
        &router_config(&["test"], default_rules(), BTreeMap::new()),
    )
    .expect("router");
    write_policy(
        app_data,
        &app_data.join("workspace"),
        r#"{"per_run_usd": 0.5}"#,
    );
}

pub fn mock_server(limit: Option<usize>, summary: &'static str) -> MockServer {
    MockServer::start(Arc::new(move |request| {
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("cloud-model");
        if is_condenser_request(&body) {
            return MockResponse::json(chat_body(
                "gen-condense",
                model,
                None,
                summary,
                50,
                20,
                5,
                None,
            ));
        }
        if let Some(limit) = limit
            && messages_len(&body) > limit
        {
            return MockResponse::status(
                400,
                Json::object(vec![(
                    "error",
                    Json::object(vec![(
                        "message",
                        Json::string("maximum context length exceeded"),
                    )]),
                )]),
            );
        }
        MockResponse::json(chat_body("gen-main", model, None, "DONE", 30, 5, 0, None))
    }))
}

pub fn is_condenser_request(body: &Json) -> bool {
    body.to_string().contains("You condense older middle turns")
}

pub fn messages_len(body: &Json) -> usize {
    body.get("messages")
        .and_then(Json::as_array)
        .map(|messages| Json::Array(messages.to_vec()).to_string().len())
        .unwrap_or(0)
}

pub fn seed_run(store: &Store, run_id: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("sess-1".to_string()),
            prompt: "TASK: finish the context management slice.".to_string(),
            bot_id: "default".to_string(),
            backend: "opencode".to_string(),
            provider: "test".to_string(),
            model: "cloud-model".to_string(),
            routing_chain: vec!["test/cloud-model".to_string()],
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-16T00:00:00Z".to_string(),
        })
        .expect("run start");
}

pub fn post_proxy(fixture: &Fixture, body: &Json) -> (u16, String) {
    let request = HttpRequest {
        method: "POST".to_string(),
        url: format!("{}/chat/completions", fixture.proxy.base_url()),
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            (
                "Authorization".to_string(),
                format!(
                    "Bearer {}",
                    fixture
                        .attribution
                        .mint(hutch_daemon::provider::proxy::Principal::Agent(
                            "default".to_string()
                        ))
                        .expect("proxy token")
                ),
            ),
        ],
        body: Some(body.to_string()),
    };
    let response = SystemHttp.send(&request).expect("proxy call");
    (response.status, response.body)
}

pub fn post_raw(server: &MockServer, body: &Json) -> u16 {
    let request = HttpRequest {
        method: "POST".to_string(),
        url: format!("{}/v1/chat/completions", server.url()),
        headers: vec![("Content-Type".to_string(), "application/json".to_string())],
        body: Some(body.to_string()),
    };
    SystemHttp.send(&request).expect("raw call").status
}

pub fn upstream_requests(server: &MockServer, condenser: bool) -> Vec<Json> {
    server
        .requests()
        .into_iter()
        .map(|request| request.json())
        .filter(|body| is_condenser_request(body) == condenser)
        .collect()
}

pub fn normalize_records(store: &Store) -> Vec<String> {
    store
        .records()
        .expect("records")
        .iter()
        .map(|record| normalize_json(record).to_string())
        .collect()
}

fn normalize_json(value: &Json) -> Json {
    match value {
        Json::Object(entries) => Json::Object(
            entries
                .iter()
                .map(|(key, value)| {
                    if key == "recorded_at" || key == "occurred_at" || key == "serving_endpoint" {
                        (key.clone(), Json::string("<volatile>"))
                    } else {
                        (key.clone(), normalize_json(value))
                    }
                })
                .collect(),
        ),
        Json::Array(items) => Json::Array(items.iter().map(normalize_json).collect()),
        other => other.clone(),
    }
}
