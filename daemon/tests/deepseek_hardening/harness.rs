use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::http::HttpRequest;
use hutch_daemon::provider::proxy::{ProxyAttribution, ProxyServer};
use hutch_daemon::provider::types::*;
use hutch_daemon::provider::{HttpTransport, SystemHttp};
use hutch_daemon::store::Store;

use crate::provider_support::*;
use crate::support::TestDir;

pub const SECRET_REF: &str = "env:DS_SECRET";

pub struct Fixture {
    pub _dir: TestDir,
    pub app_data: PathBuf,
    pub store: Arc<Store>,
    pub server: MockServer,
    pub credentials: Arc<MemoryCredentials>,
    pub attribution: Arc<ProxyAttribution>,
    pub proxy: ProxyServer,
}

pub fn fixture_with_server(
    name: &str,
    provider: ProviderRecord,
    router: RouterConfig,
    server: MockServer,
) -> Fixture {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    setup(&app_data, vec![provider], router);
    let store = open_store(&app_data);
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "ds-secret"));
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

impl Fixture {
    pub fn post(&self, run_id: &str, body: &Json) -> (u16, String) {
        self.attribution.set(run_id, "default");
        self.post_with_attribution(body)
    }

    pub fn post_conversation(
        &self,
        run_id: &str,
        conversation: &str,
        body: &Json,
    ) -> (u16, String) {
        self.attribution
            .set_conversation(run_id, "default", conversation);
        self.post_with_attribution(body)
    }

    fn post_with_attribution(&self, body: &Json) -> (u16, String) {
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

    pub fn requests(&self) -> Vec<MockRequest> {
        self.server.requests()
    }

    pub fn records(&self) -> Vec<Json> {
        self.store.records().expect("records")
    }
}

pub fn seeded_run(fixture: &Fixture, run_id: &str) {
    fixture
        .store
        .start_run(hutch_daemon::store::RunStart {
            run_id: run_id.to_string(),
            session_id: Some("sess-1".to_string()),
            prompt: "TASK: deepseek hardening.".to_string(),
            bot_id: "default".to_string(),
            backend: "opencode".to_string(),
            provider: "openrouter".to_string(),
            model: "deepseek/deepseek-v4.1-flash".to_string(),
            routing_chain: vec!["openrouter/deepseek/deepseek-v4.1-flash".to_string()],
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-22T00:00:00Z".to_string(),
        })
        .expect("run start");
}

pub fn model_record(
    id: &str,
    tier: Tier,
    context_length: u32,
    max_output_tokens: u32,
    parameters: &[&str],
    tool_formats: &[&str],
) -> ModelMetadata {
    let mut value = model(
        id,
        tier,
        context_length,
        0.0000001,
        0.000001,
        parameters,
        tool_formats,
    );
    value.max_output_tokens = max_output_tokens;
    value
}

pub fn deepseek_model(id: &str) -> ModelMetadata {
    model_record(
        id,
        Tier::Balanced,
        1_048_576,
        8_192,
        &["tools", "structured_outputs", "reasoning"],
        &["openrouter_tools"],
    )
}

pub fn deepseek_provider(url: &str, models: Vec<ModelMetadata>) -> ProviderRecord {
    provider_record(
        "openrouter",
        ProviderKind::OpenRouter,
        &format!("{url}/v1"),
        SECRET_REF,
        models,
    )
}

pub fn sticky(provider: &str, model: &str) -> RouterConfig {
    let mut bots = BTreeMap::new();
    bots.insert(
        "default".to_string(),
        BotChoice {
            sticky: true,
            provider: Some(provider.to_string()),
            model: Some(model.to_string()),
            variant: None,
            zdr: None,
            persistent: false,
        },
    );
    router_config(&[provider], default_rules(), bots)
}

pub fn proxy_body(model: &str, messages: Vec<Json>, tools: bool, stream: bool) -> Json {
    let mut entries = vec![
        ("model", Json::string(model)),
        ("messages", Json::Array(messages)),
        ("stream", Json::from(stream)),
        ("max_tokens", Json::from(256u64)),
    ];
    if tools {
        entries.push((
            "tools",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string("function")),
                (
                    "function",
                    Json::object(vec![
                        ("name", Json::string("shell")),
                        ("parameters", Json::object(vec![])),
                    ]),
                ),
            ])]),
        ));
    }
    Json::Object(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

pub fn message(role: &str, content: &str) -> Json {
    Json::object(vec![
        ("role", Json::string(role)),
        ("content", Json::string(content)),
    ])
}

pub use crate::responses::*;
