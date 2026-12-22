#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use hutch_daemon::json::Json;
use hutch_daemon::provider::proxy::{ProxyAttribution, ProxyServer};
use hutch_daemon::provider::{ModelMetadata, ProviderKind, SystemHttp, Tier};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use crate::harness::{Fixture, post_proxy, seed_run};
use crate::history::message;
use crate::provider_support::*;
use crate::support::TestDir;

pub const RUN_ID: &str = "run-prefix-stability";
pub const PROMPT_RATE: f64 = 0.00000002;
pub const COMPLETION_RATE: f64 = 0.0000005;
pub const CACHE_RATE: f64 = 0.000000015;

fn tools(name: &str) -> Json {
    Json::Array(vec![Json::object(vec![
        ("type", Json::string("function")),
        (
            "function",
            Json::object(vec![
                ("name", Json::string(name)),
                ("parameters", Json::object(vec![])),
            ]),
        ),
    ])])
}

fn step_pair(index: usize, output_bytes: usize) -> [Json; 2] {
    let assistant = message("assistant", &format!("STEP-{index} plan for prefix"));
    let tool = Json::object(vec![
        ("role", Json::string("tool")),
        ("tool_call_id", Json::string(format!("call-{index}"))),
        ("name", Json::string("shell")),
        (
            "content",
            Json::string(format!(
                "OUTPUT-{index}-START\n{}\nOUTPUT-{index}-END",
                "x".repeat(output_bytes)
            )),
        ),
    ]);
    [assistant, tool]
}

pub fn messages_with_outputs(outputs: &[usize]) -> Vec<Json> {
    let mut messages = vec![
        message("system", "You are Hutch. Standing rules: never delete."),
        message("user", "TASK: keep the request prefix stable across steps."),
    ];
    for (index, output_bytes) in outputs.iter().enumerate() {
        messages.extend(step_pair(index, *output_bytes));
    }
    messages
}

pub fn growing_messages(steps: usize, output_bytes: usize) -> Vec<Json> {
    let outputs = vec![output_bytes; steps];
    messages_with_outputs(&outputs)
}

pub fn body_with_tools(messages: Vec<Json>, tool_name: &str) -> Json {
    Json::object(vec![
        ("model", Json::string("ignored")),
        ("messages", Json::Array(messages)),
        ("stream", Json::from(false)),
        ("tools", tools(tool_name)),
    ])
}

pub fn growing_body(steps: usize, tool_name: &str, output_bytes: usize) -> Json {
    body_with_tools(growing_messages(steps, output_bytes), tool_name)
}

pub fn run_steps(fixture: &Fixture, steps: usize) -> Vec<Json> {
    fixture.attribution.set(RUN_ID, "default");
    seed_run(&fixture.store, RUN_ID);
    for step in 1..=steps {
        let body = growing_body(step, "shell", 5_000);
        let (status, response) = post_proxy(fixture, &body);
        assert_eq!(status, 200, "step {step}: {response}");
    }
    chat_requests(fixture)
}

fn chat_requests(fixture: &Fixture) -> Vec<Json> {
    fixture
        .server
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .map(|request| request.json())
        .collect()
}

pub fn assert_prefix_extends(step: usize, previous: &Json, current: &Json) {
    let previous_messages = previous
        .get("messages")
        .and_then(Json::as_array)
        .expect("previous messages");
    let current_messages = current
        .get("messages")
        .and_then(Json::as_array)
        .expect("current messages");
    assert!(
        current_messages.len() >= previous_messages.len(),
        "step {step}: message count shrank from {} to {}",
        previous_messages.len(),
        current_messages.len()
    );
    for (index, earlier) in previous_messages.iter().enumerate() {
        assert_eq!(
            &current_messages[index], earlier,
            "step {step} rewrote earlier message {index}"
        );
    }
    assert_eq!(
        previous.get("tools"),
        current.get("tools"),
        "step {step} changed the tool list"
    );
}

struct CacheState {
    tools: Option<Json>,
    messages: Vec<Json>,
}

fn cache_server() -> MockServer {
    let state = Arc::new(Mutex::new(CacheState {
        tools: None,
        messages: Vec::new(),
    }));
    MockServer::start(Arc::new(move |request| {
        if request.path.contains("/endpoints") || request.body.is_empty() {
            return MockResponse::json(endpoints_body(
                "Test",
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
        let tools = body.get("tools").cloned();
        let messages = body
            .get("messages")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        let cached = cached_prefix_tokens(&state, tools, messages);
        MockResponse::json(chat_body(
            "gen",
            &model,
            Some("Test"),
            "DONE",
            cached + 200,
            10,
            cached,
            None,
        ))
    }))
}

fn cached_prefix_tokens(
    state: &Mutex<CacheState>,
    tools: Option<Json>,
    messages: Vec<Json>,
) -> u64 {
    let mut state = state.lock().expect("cache state");
    let extends = state.tools == tools
        && messages.len() >= state.messages.len()
        && state
            .messages
            .iter()
            .enumerate()
            .all(|(index, earlier)| messages[index] == *earlier);
    let cached = if extends && !state.messages.is_empty() {
        let messages_bytes = Json::Array(state.messages.clone()).to_string().len();
        let tools_bytes = state
            .tools
            .as_ref()
            .map(|value| value.to_string().len())
            .unwrap_or(0);
        (((messages_bytes + tools_bytes) as u64) / 4).max(1)
    } else {
        0
    };
    state.tools = tools;
    state.messages = messages;
    cached
}

fn route_model(id: &str, tier: Tier, kind: ProviderKind) -> ModelMetadata {
    let format = if kind == ProviderKind::OpenRouter {
        "openrouter_tools"
    } else {
        "openai_functions"
    };
    let mut value = model(
        id,
        tier,
        100_000,
        PROMPT_RATE,
        COMPLETION_RATE,
        &["tools"],
        &[format],
    );
    value.caching.supported = true;
    value.caching.modes = vec!["implicit".to_string()];
    value.pricing.cache_read_per_token = Some(CACHE_RATE);
    value
}

pub fn route_fixture(name: &str, kind: ProviderKind) -> Fixture {
    let server = cache_server();
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let provider = provider_record(
        "test",
        kind,
        &format!("{}/v1", server.url()),
        "env:PREFIX_ROUTE",
        vec![
            route_model("cloud-model", Tier::Balanced, kind),
            route_model("cheap-model", Tier::Cheap, kind),
        ],
    );
    setup(
        &app_data,
        vec![provider],
        router_config(&["test"], default_rules(), BTreeMap::new()),
    );
    let store = Arc::new(Store::open(paths::transcript_path(&app_data)).expect("store"));
    let credentials = Arc::new(MemoryCredentials::new().with("env:PREFIX_ROUTE", "route-secret"));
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

pub fn cache_reads(fixture: &Fixture, run_id: &str) -> Vec<u64> {
    fixture
        .store
        .records()
        .expect("records")
        .iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("type").and_then(Json::as_str) == Some("cache.measurement")
        })
        .filter_map(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("cache_read_tokens"))
                .and_then(Json::as_u64)
        })
        .collect()
}

pub fn prefix_mutations(fixture: &Fixture, run_id: &str) -> Vec<Json> {
    let detail = fixture.store.run(run_id).expect("detail").expect("run");
    detail
        .unmapped
        .into_iter()
        .filter(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:router")
                && record.get("reason").and_then(Json::as_str) == Some("prefix stability")
        })
        .filter_map(|record| record.get("raw").cloned())
        .collect()
}

pub fn reasons(record: &Json) -> Vec<String> {
    record
        .get("reasons")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}
