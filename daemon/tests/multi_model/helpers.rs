#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::http::HttpRequest;
use hutch_daemon::provider::proxy::{ProxyAttribution, ProxyServer};
use hutch_daemon::provider::types::*;
use hutch_daemon::provider::{HttpTransport, SystemHttp, router_path};
use hutch_daemon::store::{RunStart, Store};

use crate::provider_support::*;

pub const SECRET_REF: &str = "env:MM_SECRET";

pub fn model_with(
    id: &str,
    tier: Tier,
    max_output_tokens: u32,
    parameters: &[&str],
    formats: &[&str],
    modalities: &[&str],
) -> ModelMetadata {
    let mut value = model(id, tier, 1_048_576, 0.000001, 0.000002, parameters, formats);
    value.max_output_tokens = max_output_tokens;
    value.modalities = modalities.iter().map(|value| value.to_string()).collect();
    value
}

pub fn png_base64(width: u32, height: u32) -> String {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 2, 0, 0, 0]);
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    hutch_daemon::provider::image::encode_base64(&bytes)
}

pub fn write_router_fields(app_data: &Path, fields: Vec<(&str, Json)>) {
    let path = router_path(app_data);
    let text = std::fs::read_to_string(&path).expect("router config");
    let mut value = json::parse(&text).expect("router json");
    if let Json::Object(entries) = &mut value {
        for (key, item) in fields {
            entries.retain(|(name, _)| name != key);
            entries.push((key.to_string(), item));
        }
    }
    std::fs::write(&path, format!("{value}\n")).expect("write router");
}

pub fn role_route(provider: &str, model: &str) -> Json {
    Json::object(vec![
        ("provider", Json::string(provider)),
        ("model", Json::string(model)),
    ])
}

pub fn chat_completion_reply(id: &str, model: &str, content: &str) -> Json {
    Json::object(vec![
        ("id", Json::string(id)),
        ("model", Json::string(model)),
        (
            "choices",
            Json::Array(vec![Json::object(vec![
                (
                    "message",
                    Json::object(vec![
                        ("role", Json::string("assistant")),
                        ("content", Json::string(content)),
                    ]),
                ),
                ("finish_reason", Json::string("stop")),
            ])]),
        ),
        (
            "usage",
            Json::object(vec![
                ("prompt_tokens", Json::from(100u64)),
                ("completion_tokens", Json::from(10u64)),
            ]),
        ),
    ])
}

pub fn message(role: &str, content: Json) -> Json {
    Json::object(vec![("role", Json::string(role)), ("content", content)])
}

pub fn tool(name: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("function")),
        (
            "function",
            Json::object(vec![
                ("name", Json::string(name)),
                ("parameters", Json::object(vec![])),
            ]),
        ),
    ])
}

pub fn proxy_request(model: &str, messages: Vec<Json>, tools: bool) -> Json {
    let mut entries = vec![
        ("model", Json::string(model)),
        ("messages", Json::Array(messages)),
        ("stream", Json::from(false)),
        ("max_tokens", Json::from(512u64)),
    ];
    if tools {
        entries.push(("tools", Json::Array(vec![tool("shell")])));
    }
    Json::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

pub struct ProxyFixture {
    pub _dir: TestDir,
    pub app_data: PathBuf,
    pub store: Arc<Store>,
    pub server: MockServer,
    pub credentials: Arc<MemoryCredentials>,
    pub attribution: Arc<ProxyAttribution>,
    pub proxy: ProxyServer,
}

pub fn proxy_fixture(
    name: &str,
    provider: ProviderRecord,
    mut router: RouterConfig,
    server: MockServer,
) -> ProxyFixture {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let mut bots = router.bots.clone();
    if !bots.contains_key("default") {
        bots.insert(
            "default".to_string(),
            BotChoice {
                sticky: false,
                provider: None,
                model: None,
                variant: None,
                zdr: None,
                persistent: false,
            },
        );
    }
    router.bots = bots;
    setup(&app_data, vec![provider], router);
    let store = open_store(&app_data);
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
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
    ProxyFixture {
        _dir: dir,
        app_data,
        store,
        server,
        credentials,
        attribution,
        proxy,
    }
}

impl ProxyFixture {
    pub fn seeded(&self, run_id: &str) {
        self.store
            .start_run(RunStart {
                run_id: run_id.to_string(),
                session_id: Some("sess-mm".to_string()),
                prompt: "multi-model test".to_string(),
                bot_id: "default".to_string(),
                backend: "zeroclaw".to_string(),
                provider: "openrouter".to_string(),
                model: "model".to_string(),
                routing_chain: vec!["openrouter/model".to_string()],
                routing_index: 0,
                turn: 1,
                occurred_at: "2026-12-24T00:00:00Z".to_string(),
            })
            .expect("seed run");
    }

    pub fn post(&self, run_id: &str, body: &Json) -> (u16, String) {
        self.attribution.set(run_id, "default");
        let request = HttpRequest {
            method: "POST".to_string(),
            url: format!("{}/chat/completions", self.proxy.base_url()),
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                (
                    "Authorization".to_string(),
                    format!(
                        "Bearer {}",
                        self.attribution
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

    pub fn chat_bodies(&self) -> Vec<Json> {
        self.server
            .requests()
            .into_iter()
            .filter(|request| request.path.ends_with("/chat/completions"))
            .map(|request| request.json())
            .collect()
    }
}

pub fn provider_record_with(
    id: &str,
    kind: ProviderKind,
    url: &str,
    models: Vec<ModelMetadata>,
) -> ProviderRecord {
    provider_record(id, kind, &format!("{url}/v1"), SECRET_REF, models)
}

pub fn rules_for(provider: &str, model: &str) -> Vec<DifficultyRule> {
    let mut rules = default_rules();
    for rule in &mut rules {
        rule.provider = Some(provider.to_string());
        rule.model = Some(model.to_string());
    }
    rules
}

pub fn router_for(providers: &[&str], rules: Vec<DifficultyRule>) -> RouterConfig {
    router_config(providers, rules, BTreeMap::new())
}
