#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::{BotKey, Fallback, ModelMetadata, ProviderRecord, RouterConfig, Tier};
use hutch_daemon::store::{RunDetail, Store};
use hutch_daemon::supervisor::{Supervisor, paths};

use crate::harness_support::{config, pin_for, write_fake};
use crate::provider_support::*;

pub const TOKEN: &str = "proxy-test-token-0123456789";

pub const FAKE_PROXY_ACP: &str = include_str!("fake_acp.py");

pub struct Harness {
    pub dir: TestDir,
    pub app_data: PathBuf,
    pub credentials: Arc<MemoryCredentials>,
    pub channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str, provider: ProviderRecord, router: RouterConfig, request: &Json) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        setup(&app_data, vec![provider], router);
        std::fs::create_dir_all(app_data.join("zeroclaw")).expect("config dir");
        for agent in ["bot-a", "bot-b"] {
            let workspace = dir.path().join("workspace");
            crate::harness_support::write_agent_with_tools(
                &app_data,
                agent,
                &workspace,
                &["write_file"],
            );
        }
        std::fs::write(app_data.join("zeroclaw/request.json"), request.to_string())
            .expect("request spec");
        let credentials = Arc::new(
            MemoryCredentials::new()
                .with("env:OPENROUTER_TEST", "open-secret")
                .with("keychain:hutch/openrouter/bot-a", "bot-a-secret")
                .with("keychain:hutch/openrouter/bot-b", "bot-b-secret")
                .with("keychain:hutch/openrouter/default", "default-secret"),
        );
        let fake = write_fake(dir.path(), "proxy-acp", FAKE_PROXY_ACP);
        let pin = pin_for(&fake, "0.9.0", name);
        let mut settings = config(app_data.clone(), Some(fake), pin, Duration::from_secs(2));
        settings.credential_store = Some(credentials.clone());
        let mut supervisor = Supervisor::new(settings).expect("supervisor");
        supervisor.start().expect("start");
        let channel = Channel::start(
            supervisor,
            ChannelConfig {
                port: 0,
                token: TOKEN.to_string(),
                provider: "openrouter".to_string(),
                model: "vendor/primary".to_string(),
            },
        )
        .expect("channel");
        let port = channel.port();
        Self {
            dir,
            app_data,
            credentials,
            channel: Some(channel),
            port,
        }
    }

    pub fn set_request(&self, request: &Json) {
        std::fs::write(
            self.app_data.join("zeroclaw/request.json"),
            request.to_string(),
        )
        .expect("request spec");
    }

    pub fn run(&self, prompt: &str, bot_id: &str) -> RunDetail {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string(bot_id)),
        ]);
        let key = format!("proxy-{prompt}-{bot_id}");
        let (status, response) = call(
            self.port,
            "POST",
            "/v1/runs",
            Some(TOKEN),
            &[("Idempotency-Key", &key)],
            &body.to_string(),
        );
        assert_eq!(status, 201, "{response}");
        let run_id = json::parse(&response)
            .expect("run json")
            .get("id")
            .and_then(Json::as_str)
            .expect("run id")
            .to_string();
        wait_terminal(&self.app_data, &run_id)
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
    }
}

pub fn call(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    extra: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let auth = token
        .map(|token| format!("Authorization: Bearer {token}\r\n"))
        .unwrap_or_default();
    let extra: String = extra
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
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

pub fn wait_terminal(app_data: &Path, run_id: &str) -> RunDetail {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Ok(store) = Store::open(paths::transcript_path(app_data))
            && let Some(detail) = store.run(run_id).expect("detail")
            && detail.run.terminal
        {
            return detail;
        }
        if Instant::now() >= deadline {
            panic!("run {run_id} did not become terminal");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub fn proxied_provider(url: &str, models: Vec<ModelMetadata>) -> ProviderRecord {
    let mut provider = openrouter_record(url, models);
    provider.bot_keys = vec![bot_key("bot-a"), bot_key("bot-b"), bot_key("default")];
    provider
}

fn bot_key(bot_id: &str) -> BotKey {
    BotKey {
        bot_id: bot_id.to_string(),
        key_ref: format!("keychain:hutch/openrouter/{bot_id}"),
        provider_spend_limit_usd: 2.0,
        limit_enforced_by: "provider".to_string(),
        hutch_cap_usd: None,
    }
}

pub fn with_fallbacks(
    mut provider: ProviderRecord,
    bot_id: &str,
    models: &[&str],
) -> ProviderRecord {
    provider.fallbacks = vec![Fallback {
        bot_id: bot_id.to_string(),
        models: models.iter().map(|value| value.to_string()).collect(),
        triggers: vec![
            "outage".to_string(),
            "rate_limit".to_string(),
            "context_error".to_string(),
        ],
        visible_in_transcript: true,
    }];
    provider
}

pub fn sticky_router(provider: &str, bot_id: &str, model: &str) -> RouterConfig {
    let mut bots = BTreeMap::new();
    bots.insert(
        bot_id.to_string(),
        hutch_daemon::provider::BotChoice {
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

pub fn proxy_request(model: &str) -> Json {
    Json::object(vec![
        ("model", Json::string(model)),
        ("stream", Json::from(true)),
        (
            "stream_options",
            Json::object(vec![("include_usage", Json::from(true))]),
        ),
        (
            "messages",
            Json::Array(vec![
                Json::object(vec![
                    ("role", Json::string("system")),
                    (
                        "content",
                        Json::string("You are a careful test agent. Follow the rules precisely.\n"),
                    ),
                ]),
                Json::object(vec![
                    ("role", Json::string("user")),
                    ("content", Json::string("Reply with PONG.")),
                ]),
            ]),
        ),
        (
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
        ),
    ])
}

#[allow(clippy::too_many_arguments)]
pub fn sse_chat(
    id: &str,
    model: &str,
    provider: Option<&str>,
    content: &str,
    input: u64,
    output: u64,
    cached: Option<u64>,
    cost: Option<f64>,
) -> String {
    let mut first = vec![
        ("id".to_string(), Json::string(id)),
        ("model".to_string(), Json::string(model)),
        (
            "choices".to_string(),
            Json::Array(vec![Json::object(vec![(
                "delta",
                Json::object(vec![("content", Json::string(content))]),
            )])]),
        ),
    ];
    if let Some(provider) = provider {
        first.push(("provider".to_string(), Json::string(provider)));
    }
    let mut usage = vec![
        ("prompt_tokens".to_string(), Json::from(input)),
        ("completion_tokens".to_string(), Json::from(output)),
    ];
    if let Some(cached) = cached {
        usage.push((
            "prompt_tokens_details".to_string(),
            Json::object(vec![("cached_tokens", Json::from(cached))]),
        ));
    }
    if let Some(cost) = cost {
        usage.push(("cost".to_string(), Json::from(cost)));
    }
    let final_chunk = Json::Object(vec![
        ("id".to_string(), Json::string(id)),
        ("model".to_string(), Json::string(model)),
        ("choices".to_string(), Json::Array(vec![])),
        ("usage".to_string(), Json::Object(usage)),
    ]);
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        Json::Object(first),
        final_chunk
    )
}

pub const PROMPT_RATE: f64 = 0.00000002;
pub const COMPLETION_RATE: f64 = 0.0000005;
pub const CACHE_RATE: f64 = 0.000000015;

pub fn cached_model(id: &str) -> ModelMetadata {
    let mut value = model(
        id,
        Tier::Balanced,
        100_000,
        PROMPT_RATE,
        COMPLETION_RATE,
        &["tools", "structured_outputs", "temperature"],
        &["openrouter_tools"],
    );
    value.pricing.cache_read_per_token = Some(CACHE_RATE);
    value.caching.supported = true;
    value.caching.modes = vec!["implicit".to_string()];
    value
}

pub fn costing_server(cached: Option<u64>, serve_provider: &'static str) -> MockServer {
    MockServer::start(Arc::new(move |request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body(
                "Relace",
                PROMPT_RATE,
                COMPLETION_RATE,
                CACHE_RATE,
            ));
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let provider = (serve_provider != "Ghost").then_some(serve_provider);
        let cost =
            (serve_provider != "Ghost").then_some(1000.0 * PROMPT_RATE + 10.0 * COMPLETION_RATE);
        mock_response(sse_chat(
            "gen-proxy-1",
            &model,
            provider,
            "PONG",
            1000,
            10,
            cached,
            cost,
        ))
    }))
}

pub fn event<'a>(detail: &'a RunDetail, kind: &str) -> &'a Json {
    detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some(kind))
        .unwrap_or_else(|| panic!("missing {kind}"))
}

pub fn payload<'a>(detail: &'a RunDetail, kind: &str) -> &'a Json {
    event(detail, kind).get("payload").expect("payload")
}

pub fn nested<'a>(value: &'a Json, path: &[&str]) -> &'a Json {
    let mut current = value;
    for key in path {
        current = current.get(key).expect("json path");
    }
    current
}

pub fn mock_response(body: String) -> MockResponse {
    MockResponse { status: 200, body }
}
