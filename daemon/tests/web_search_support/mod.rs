use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hutch_daemon::bots::config::{self as bot_config, BotConfig, MemoryConfig, Schedule};
use hutch_daemon::json::Json;
use hutch_daemon::policy::{Approval, ApprovalState, PolicyGate};
use hutch_daemon::provider::http::SystemHttp;
use hutch_daemon::provider::{Tier, write_provider_record, write_router_config};
use hutch_daemon::skills::{self, gate};
use hutch_daemon::store::{RunDetail, RunStart, Store};
use hutch_daemon::time::now_rfc3339;
use hutch_daemon::websearch::{WebSearchHost, WebSearchInput, ZDR_NOTICE};

use crate::support::*;

pub const MARKER: &str = "Web search sits outside Zero Data Retention routing";

pub fn bot(id: &str, tools: &[&str]) -> BotConfig {
    BotConfig {
        id: id.to_string(),
        name: format!("Bot {id}"),
        face: format!("resident-{id}"),
        job_description: format!("{id} jobs"),
        persona: format!("{id}-PERSONA"),
        tools: tools.iter().map(|tool| tool.to_string()).collect(),
        workspace: format!("work/{id}"),
        schedule: Schedule::Manual,
        triggers: Vec::new(),
        memory: MemoryConfig::default(),
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: Vec::new(),
    }
}

pub fn write_skill(app_data: &Path, id: &str, web_search: bool) {
    let root = app_data.join("skills").join(id);
    std::fs::create_dir_all(&root).expect("skill dir");
    let declaration = if id == "quiet" {
        "allowed-tools: web_search\n"
    } else {
        ""
    };
    std::fs::write(
        root.join("SKILL.md"),
        format!(
            "---\nname: {id}\ndescription: test skill\n{declaration}---\n\nInstructions for {id}.\n"
        ),
    )
    .expect("SKILL.md");
    if web_search {
        std::fs::write(
            root.join("skill.json"),
            r#"{"schema_version":"1.0.0","web_search":true}"#,
        )
        .expect("skill.json");
    }
}

fn write_policy(app_data: &Path, caps: &str) {
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    for bot_id in ["alpha", "gamma"] {
        std::fs::create_dir_all(app_data.join("work").join(bot_id)).expect("bot workspace");
    }
    let policy = format!(
        r#"{{
          "policy_version":"1.0.0",
          "workspace":"{}",
          "park_ttl_seconds":60,
          "barred_classes":["sign"],
          "allowlists":{{
            "domains":[{{"id":"openrouter","value":"openrouter.ai","classes":["network"],"auto_allow":true}}],
            "paths":[{{"id":"ws","value":"{}","auto_allow":true}}]
          }},
          "caps":{caps},
          "profile_by_bot":{{}}
        }}"#,
        workspace.display(),
        workspace.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
}

fn citation(title: &str, url: &str, content: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("url_citation")),
        (
            "url_citation",
            Json::object(vec![
                ("title", Json::string(title)),
                ("url", Json::string(url)),
                ("content", Json::string(content)),
            ]),
        ),
    ])
}

pub fn known_response() -> Json {
    Json::object(vec![
        ("id", Json::string("gen-search-1")),
        ("model", Json::string("vendor/cheap")),
        ("provider", Json::string("Relace")),
        (
            "choices",
            Json::Array(vec![Json::object(vec![(
                "message",
                Json::object(vec![
                    ("role", Json::string("assistant")),
                    ("content", Json::string("The answer is 42.")),
                    (
                        "annotations",
                        Json::Array(vec![
                            citation("A", "https://a.example/1", "snippet A"),
                            citation("B", "https://b.example/2", "snippet B"),
                            citation("C", "https://c.example/3", "snippet C"),
                        ]),
                    ),
                ]),
            )])]),
        ),
        (
            "usage",
            Json::object(vec![
                ("prompt_tokens", Json::from(100)),
                ("completion_tokens", Json::from(20)),
                (
                    "server_tool_use_details",
                    Json::object(vec![("web_search_requests", Json::from(1))]),
                ),
            ]),
        ),
    ])
}

pub fn unknown_response() -> Json {
    Json::object(vec![
        ("id", Json::string("gen-search-unknown")),
        ("model", Json::string("vendor/cheap")),
        (
            "choices",
            Json::Array(vec![Json::object(vec![(
                "message",
                Json::object(vec![
                    ("role", Json::string("assistant")),
                    ("content", Json::string("Search ran without cost details.")),
                    (
                        "annotations",
                        Json::Array(vec![citation("U", "https://u.example/1", "snippet")]),
                    ),
                ]),
            )])]),
        ),
        ("usage", Json::object(vec![])),
    ])
}

pub struct Env {
    pub _dir: TestDir,
    pub _server: MockServer,
    pub requests: Arc<Mutex<Vec<Json>>>,
    pub store: Arc<Store>,
    pub gate: Arc<PolicyGate>,
    pub host: WebSearchHost,
}

impl Env {
    pub fn new(name: &str, caps: &str, response: Json) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        write_policy(&app_data, caps);
        write_skill(&app_data, "searchy", true);
        write_skill(&app_data, "quiet", false);
        bot_config::save(&app_data, &bot("alpha", &["web_search"])).expect("alpha");
        bot_config::save(&app_data, &bot("gamma", &["shell"])).expect("gamma");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&requests);
        let server = MockServer::start(Arc::new(move |request| {
            if request.path.ends_with("/chat/completions") {
                sink.lock().expect("requests").push(request.json());
                return MockResponse::json(response.clone());
            }
            MockResponse::status(404, error_body("unexpected path"))
        }));
        let model_meta = model(
            "vendor/cheap",
            Tier::Cheap,
            123_456,
            0.0000001,
            0.000001,
            &["tools"],
            &["openrouter_tools"],
        );
        let provider = openrouter_record(server.url(), vec![model_meta]);
        write_provider_record(&app_data, &provider).expect("provider");
        write_router_config(
            &app_data,
            &router_config(&["openrouter"], default_rules(), BTreeMap::new()),
        )
        .expect("router");
        let store = open_store(&app_data);
        let gate = Arc::new(PolicyGate::open(&app_data, Arc::clone(&store)).expect("gate"));
        for id in ["searchy", "quiet"] {
            let skill = skills::load_skill(&app_data, id).expect("skill");
            gate::pass_gate(&store, &skill, &skill.digest).expect("gate pass");
        }
        let host = WebSearchHost::new(
            &app_data,
            Arc::clone(&store),
            Arc::clone(&gate),
            Arc::new(SystemHttp),
            openrouter_credentials(),
        );
        Self {
            _dir: dir,
            _server: server,
            requests,
            store,
            gate,
            host,
        }
    }

    pub fn start_run(&self, run_id: &str, bot_id: &str, prompt: &str) {
        self.store
            .start_run(RunStart {
                run_id: run_id.to_string(),
                session_id: Some("sess-web".to_string()),
                prompt: prompt.to_string(),
                bot_id: bot_id.to_string(),
                backend: "zeroclaw".to_string(),
                provider: "openrouter".to_string(),
                model: "vendor/cheap".to_string(),
                routing_chain: Vec::new(),
                routing_index: 0,
                turn: 1,
                occurred_at: now_rfc3339(),
            })
            .expect("start run");
    }

    pub fn detail(&self, run_id: &str) -> RunDetail {
        self.store.run(run_id).expect("detail").expect("run")
    }
}

pub fn event<'a>(detail: &'a RunDetail, kind: &str) -> &'a Json {
    detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some(kind))
        .unwrap_or_else(|| panic!("missing event {kind}"))
}

pub fn input(query: &str) -> WebSearchInput {
    WebSearchInput {
        query: query.to_string(),
        max_results: 5,
        freshness: None,
        depth: None,
    }
}

pub fn spawn_approver(
    gate: Arc<PolicyGate>,
    tool: &'static str,
) -> std::thread::JoinHandle<Approval> {
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let pending = gate
                .approvals(Some(ApprovalState::Pending))
                .unwrap_or_default();
            if let Some(approval) = pending.iter().find(|approval| approval.action_tool == tool) {
                return gate
                    .decide(&approval.id, "approve_once", "test-approver")
                    .expect("decide");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("approval for {tool} never parked");
    })
}

pub fn assert_proposal_card(detail: &RunDetail) {
    let proposed = event(detail, "tool.proposed");
    let raw = proposed
        .get("payload")
        .and_then(|value| value.get("raw_input"))
        .expect("raw input");
    assert_eq!(
        raw.get("zdr_notice").and_then(Json::as_str),
        Some(ZDR_NOTICE)
    );
    let card = raw.get("card").expect("card");
    assert!(
        card.get("title")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("outside Zero Data Retention routing")
    );
    assert!(MARKER.len() > 10);
}

pub fn assert_receipt_and_record(env: &Env, detail: &RunDetail) {
    let executed = event(detail, "tool.executed");
    let receipt = executed
        .get("payload")
        .and_then(|value| value.get("receipt"))
        .expect("receipt");
    assert!(
        receipt
            .get("target")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("outside Zero Data Retention routing")
    );
    let receipt_output = receipt.get("output").and_then(Json::as_str).unwrap_or("");
    assert!(receipt_output.contains(ZDR_NOTICE));
    assert!(receipt_output.contains("Per-result cost"));
    let records = env.store.records().expect("records");
    let search_record = records
        .iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some("run-web-known")
                && record.get("source").and_then(Json::as_str) == Some("hutch:web_search")
        })
        .expect("search record");
    let raw = search_record.get("raw").expect("raw");
    let per_result = raw
        .get("per_result_cost_usd")
        .and_then(Json::as_f64)
        .expect("per result");
    assert!((per_result - 0.007 / 3.0).abs() < 1e-9, "{per_result}");
    assert_eq!(
        raw.get("search_cost_usd").and_then(Json::as_f64),
        Some(0.007)
    );
    assert_eq!(
        raw.get("zdr_notice").and_then(Json::as_str),
        Some(ZDR_NOTICE)
    );
}
