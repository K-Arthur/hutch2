#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use hutch_daemon::bots::config::{self, BotConfig, MemoryConfig, Schedule};
use hutch_daemon::bots::memory;
use hutch_daemon::json::Json;
use hutch_daemon::policy::{GateOutcome, PolicyGate, bridge};
use hutch_daemon::provider::{Difficulty, ProviderKind, Router, RunRequest, Tier};
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::time::now_rfc3339;
use hutch_policy::PolicyDecision;

use support::*;

type Captured = Arc<Mutex<Vec<Json>>>;

fn bot(id: &str, persona: &str, tools: &[&str], shared: &[&str]) -> BotConfig {
    BotConfig {
        id: id.to_string(),
        name: format!("Bot {id}"),
        face: format!("resident-{id}"),
        job_description: format!("{id} jobs"),
        persona: persona.to_string(),
        tools: tools.iter().map(|tool| tool.to_string()).collect(),
        workspace: format!("work/{id}"),
        schedule: Schedule::Manual,
        triggers: Vec::new(),
        memory: MemoryConfig {
            shared_with: shared.iter().map(|id| id.to_string()).collect(),
        },
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: Vec::new(),
    }
}

fn write_memory(path: &std::path::Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("memory dir");
    }
    std::fs::write(path, text).expect("write memory");
}

fn router_env(name: &str, captured: Captured) -> (TestDir, MockServer, Router, Arc<Store>) {
    let dir = TestDir::new(name);
    let sink = Arc::clone(&captured);
    let server = MockServer::start(Arc::new(move |request| {
        if request.path.ends_with("/chat/completions") {
            let body = request.json();
            sink.lock().expect("capture").push(body.clone());
            let model = body.get("model").and_then(Json::as_str).unwrap_or("");
            return MockResponse::json(chat_body("gen-1", model, None, "PONG", 100, 10, 0, None));
        }
        MockResponse::status(404, error_body("unexpected path"))
    }));
    let provider = provider_record(
        "openai",
        ProviderKind::OpenAi,
        &format!("{}/v1", server.url()),
        "env:OPENAI_TEST",
        vec![model(
            "gpt-cheap",
            Tier::Cheap,
            100_000,
            0.0000001,
            0.000001,
            &[],
            &["none"],
        )],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openai"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with("env:OPENAI_TEST", "open-secret"));
    let router = make_router(&dir.app_data(), Arc::clone(&store), credentials);
    (dir, server, router, store)
}

fn run_bot(router: &Router, bot_id: &str, prompt: &str) -> Json {
    let mut request = RunRequest::new(prompt);
    request.bot_id = bot_id.to_string();
    request.difficulty = Difficulty::Trivial;
    router.run_task(request).expect("bot run").to_json()
}

fn prefix_of(body: &Json) -> String {
    body.get("messages")
        .and_then(Json::as_array)
        .and_then(|messages| messages.first())
        .and_then(|message| message.get("content"))
        .and_then(Json::as_str)
        .expect("system prefix")
        .to_string()
}

fn prefix_after(router: &Router, captured: &Captured, bot_id: &str, prompt: &str) -> String {
    run_bot(router, bot_id, prompt);
    let bodies = captured.lock().expect("capture");
    prefix_of(bodies.last().expect("request body"))
}

fn start_run(store: &Store, run_id: &str, bot_id: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("sess-1".to_string()),
            prompt: "say hello".to_string(),
            bot_id: bot_id.to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: now_rfc3339(),
        })
        .expect("start run");
}

fn evaluate(gate: &PolicyGate, run_id: &str, tool: &str) -> PolicyDecision {
    let permission = bridge::AcpPermission {
        session_id: Some("sess-1".to_string()),
        source_approval_id: "approval-source-1".to_string(),
        tool: tool.to_string(),
        summary: "command: echo hi".to_string(),
        summary_truncated: false,
        option_ids: vec!["allow-once".to_string()],
        option_kinds: vec!["allow_once".to_string()],
        raw_input: Json::object(vec![("tool", Json::string(tool))]),
    };
    match gate
        .evaluate(&permission, run_id, &now_rfc3339())
        .expect("evaluate")
    {
        GateOutcome::Immediate(decision) => decision,
        GateOutcome::Parked { decision, .. } => decision,
    }
}

fn assert_memory_prefixes(alpha: &str, beta: &str) {
    assert!(alpha.contains("ALPHA-PERSONA") && alpha.contains("SHARED-ABOUT"));
    assert!(alpha.contains("## Memory: alpha") && alpha.contains("ALPHA-PRIVATE"));
    assert!(!alpha.contains("BETA-PRIVATE") && !alpha.contains("BETA-PERSONA"));
    assert!(beta.contains("BETA-PERSONA") && beta.contains("SHARED-ABOUT"));
    assert!(beta.contains("## Memory: beta") && beta.contains("BETA-PRIVATE"));
    assert!(!beta.contains("ALPHA-PRIVATE") && !beta.contains("ALPHA-PERSONA"));
    let system_at = alpha.find("[system]").expect("system layer");
    let memory_at = alpha.find("[memory]").expect("memory layer");
    let about_at = alpha.find("SHARED-ABOUT").expect("about you");
    let own_at = alpha.find("ALPHA-PRIVATE").expect("own memory");
    assert!(system_at < memory_at && memory_at < about_at && about_at < own_at);
}

fn assert_run_records(store: &Store, outcome: &Json, bot_id: &str) {
    let outcome_id = run_id(outcome);
    let detail = store.run(&outcome_id).expect("detail").expect("run");
    let started = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
        .expect("run.started");
    assert_eq!(
        field(started, &["payload", "bot_id"]).as_str(),
        Some(bot_id)
    );
    let decision = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("routing.decision"))
        .expect("routing.decision");
    let layers = field(decision, &["payload", "assembly", "stable_layers"])
        .as_array()
        .expect("stable_layers");
    let names: Vec<&str> = layers.iter().filter_map(Json::as_str).collect();
    assert_eq!(names, vec!["system", "memory"]);
}

fn assert_tool_set_separation(app_data: &std::path::Path, store: &Arc<Store>) {
    start_run(store, "run-alpha-tool", "alpha");
    start_run(store, "run-beta-tool", "beta");
    let gate = PolicyGate::open(app_data, Arc::clone(store)).expect("policy gate");
    let alpha = evaluate(&gate, "run-alpha-tool", "shell");
    let beta = evaluate(&gate, "run-beta-tool", "shell");
    assert_ne!(alpha.reason_code.as_str(), "denied_permission_tier");
    assert_eq!(beta.decision.as_str(), "deny");
    assert_eq!(beta.reason_code.as_str(), "denied_permission_tier");
    assert_eq!(beta.matched_rule.id.as_deref(), Some("bot-tools:beta"));
    assert!(beta.explanation.contains("tool set"));
    let records = store.records().expect("records");
    for (run_id, reason) in [
        ("run-alpha-tool", alpha.reason_code.as_str()),
        ("run-beta-tool", "denied_permission_tier"),
    ] {
        let record = records
            .iter()
            .find(|record| {
                record.get("run_id").and_then(Json::as_str) == Some(run_id)
                    && record.get("type").and_then(Json::as_str) == Some("policy.decision")
            })
            .expect("policy decision record");
        let decision = record
            .get("payload")
            .and_then(|payload| payload.get("decision"))
            .expect("decision");
        assert_eq!(
            decision.get("reason_code").and_then(Json::as_str),
            Some(reason)
        );
    }
}

fn assert_memory_write_events(store: &Store, run_id: &str) {
    let detail = store.run(run_id).expect("detail").expect("run");
    let proposed = detail
        .events
        .iter()
        .find(|event| {
            event.get("type").and_then(Json::as_str) == Some("tool.proposed")
                && field(event, &["payload", "tool_name"]).as_str() == Some("memory.write")
        })
        .expect("memory.write proposed");
    assert_eq!(
        field(proposed, &["payload", "raw_input", "file"]).as_str(),
        Some("memory/bots/alpha.md")
    );
    let change = field(proposed, &["payload", "raw_input", "change"])
        .as_str()
        .expect("change");
    assert!(change.contains("+ ALPHA-PRIVATE: run wrote this fact."));
    assert_eq!(
        proposed.get("schema_version").and_then(Json::as_str),
        Some(hutch_daemon::store::SCHEMA_VERSION)
    );
    let executed = detail
        .events
        .iter()
        .find(|event| {
            event.get("type").and_then(Json::as_str) == Some("tool.executed")
                && field(event, &["payload", "tool_name"]).as_str() == Some("memory.write")
        })
        .expect("memory.write executed");
    let receipt = field(executed, &["payload", "receipt"]);
    assert_eq!(
        receipt.get("target").and_then(Json::as_str),
        Some("memory/bots/alpha.md")
    );
    let output = receipt
        .get("output")
        .and_then(Json::as_str)
        .expect("output");
    assert!(output.contains("+ ALPHA-PRIVATE: run wrote this fact."));
    assert_eq!(
        receipt.get("output_truncated").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(executed.get("run_id").and_then(Json::as_str), Some(run_id));
}

#[test]
fn two_bots_run_side_by_side_without_memory_or_tool_bleed() {
    let captured: Captured = Arc::new(Mutex::new(Vec::new()));
    let (dir, _server, router, store) = router_env("bots-no-bleed", Arc::clone(&captured));
    let app_data = dir.app_data();
    write_memory(
        &memory::about_you_path(&app_data),
        "SHARED-ABOUT: lives in Toronto.",
    );
    write_memory(
        &memory::bot_memory_path(&app_data, "alpha"),
        "ALPHA-PRIVATE: metric units.",
    );
    write_memory(
        &memory::bot_memory_path(&app_data, "beta"),
        "BETA-PRIVATE: cite sources.",
    );
    config::save(&app_data, &bot("alpha", "ALPHA-PERSONA", &["shell"], &[])).expect("alpha");
    config::save(
        &app_data,
        &bot("beta", "BETA-PERSONA", &["http_request"], &[]),
    )
    .expect("beta");
    let alpha = run_bot(&router, "alpha", "hello from alpha");
    let beta = run_bot(&router, "beta", "hello from beta");
    let bodies = captured.lock().expect("capture").clone();
    assert_eq!(bodies.len(), 2);
    assert_memory_prefixes(&prefix_of(&bodies[0]), &prefix_of(&bodies[1]));
    assert_run_records(&store, &alpha, "alpha");
    assert_run_records(&store, &beta, "beta");
    assert_tool_set_separation(&app_data, &store);
}

#[test]
fn memory_edit_and_run_writes_change_the_next_run() {
    let captured: Captured = Arc::new(Mutex::new(Vec::new()));
    let (dir, _server, router, store) = router_env("bots-memory-edit", Arc::clone(&captured));
    let app_data = dir.app_data();
    write_memory(
        &memory::about_you_path(&app_data),
        "SHARED-ABOUT: lives in Toronto.",
    );
    let memory_file = memory::bot_memory_path(&app_data, "alpha");
    write_memory(&memory_file, "ALPHA-PRIVATE: use metric units.");
    config::save(&app_data, &bot("alpha", "ALPHA-PERSONA", &["shell"], &[])).expect("alpha");
    let first = run_bot(&router, "alpha", "first run");
    let first_id = run_id(&first);
    let first_detail = store.run(&first_id).expect("detail").expect("first run");
    let snapshot = Json::Array(first_detail.events.clone()).to_string();
    let unmapped = Json::Array(first_detail.unmapped.clone()).to_string();
    {
        let bodies = captured.lock().expect("capture");
        assert!(prefix_of(bodies.last().expect("first body")).contains("metric units"));
    }

    write_memory(
        &memory_file,
        "ALPHA-PRIVATE: use imperial units and answer in French.",
    );
    let second = run_bot(&router, "alpha", "second run");
    let second_id = run_id(&second);
    let prefix = {
        let bodies = captured.lock().expect("capture");
        prefix_of(bodies.last().expect("second body"))
    };
    assert!(prefix.contains("imperial units") && prefix.contains("answer in French"));
    assert!(!prefix.contains("metric units"));
    let after = store.run(&first_id).expect("detail").expect("first run");
    assert_eq!(Json::Array(after.events.clone()).to_string(), snapshot);
    assert_eq!(Json::Array(after.unmapped.clone()).to_string(), unmapped);

    memory::write_for_run(
        &app_data,
        &store,
        &second_id,
        "ALPHA-PRIVATE: run wrote this fact.\nSecond line.",
    )
    .expect("memory write");
    assert_memory_write_events(&store, &second_id);
    let third = prefix_after(&router, &captured, "alpha", "third run");
    assert!(third.contains("run wrote this fact") && third.contains("Second line."));
}

#[test]
fn cross_bot_memory_needs_an_explicit_revocable_grant() {
    let captured: Captured = Arc::new(Mutex::new(Vec::new()));
    let (dir, _server, router, _store) = router_env("bots-memory-grant", Arc::clone(&captured));
    let app_data = dir.app_data();
    write_memory(&memory::about_you_path(&app_data), "SHARED-ABOUT.");
    write_memory(
        &memory::bot_memory_path(&app_data, "alpha"),
        "ALPHA-SECRET.",
    );
    write_memory(&memory::bot_memory_path(&app_data, "beta"), "BETA-OWN.");
    config::save(&app_data, &bot("alpha", "ALPHA-PERSONA", &["shell"], &[])).expect("alpha");
    config::save(&app_data, &bot("beta", "BETA-PERSONA", &["shell"], &[])).expect("beta");
    let prefix = prefix_after(&router, &captured, "beta", "no grant");
    assert!(!prefix.contains("ALPHA-SECRET") && prefix.contains("BETA-OWN"));
    config::save(
        &app_data,
        &bot("alpha", "ALPHA-PERSONA", &["shell"], &["beta"]),
    )
    .expect("grant");
    let prefix = prefix_after(&router, &captured, "beta", "granted");
    assert!(prefix.contains("## Memory: alpha") && prefix.contains("ALPHA-SECRET"));
    config::save(&app_data, &bot("alpha", "ALPHA-PERSONA", &["shell"], &[])).expect("revoke");
    assert!(!prefix_after(&router, &captured, "beta", "revoked").contains("ALPHA-SECRET"));
}

#[test]
fn memory_load_refuses_an_invalid_bot_id() {
    let dir = TestDir::new("bots-memory-invalid-id");
    let error = memory::load(&dir.app_data(), "../escape").expect_err("invalid id");
    assert!(error.contains("bot id"), "{error}");
}

#[test]
fn an_unknown_bot_run_has_no_tools() {
    let captured: Captured = Arc::new(Mutex::new(Vec::new()));
    let (dir, _server, _router, store) = router_env("bots-unknown-tool", captured);
    start_run(&store, "run-ghost-tool", "ghost");
    let gate = PolicyGate::open(&dir.app_data(), Arc::clone(&store)).expect("policy gate");
    let decision = evaluate(&gate, "run-ghost-tool", "shell");
    assert_eq!(decision.decision.as_str(), "deny");
    assert_eq!(decision.reason_code.as_str(), "denied_permission_tier");
}
