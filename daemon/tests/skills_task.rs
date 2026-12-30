#[path = "provider_support/mod.rs"]
mod support;
use hutch_daemon::bots::config::{BotConfig, MemoryConfig, Schedule};
use hutch_daemon::bots::{config as bot_config, memory};
use hutch_daemon::json::Json;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::provider::{
    Difficulty, ProviderKind, Router, RunRequest, Tier, write_provider_record, write_router_config,
};
use hutch_daemon::skills::{self, gate, runner};
use hutch_daemon::store::{RunDetail, RunStart, Store};
use hutch_daemon::time::now_rfc3339;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use support::*;
type Captured = Arc<Mutex<Vec<Json>>>;
const MARKER: &str = "FULL-INSTRUCTION-MARKER-42";
fn write_skill(app_data: &Path) {
    let root = app_data.join("skills").join("notes");
    std::fs::create_dir_all(root.join("scripts")).expect("skill dirs");
    let md = format!(
        "---\nname: Notes Helper\ndescription: Composes a note summary.\nallowed-tools: write_file, shell\n---\n\nUse compose to turn input.txt into summary.txt. Marker: {MARKER}.\n"
    );
    std::fs::write(root.join("SKILL.md"), md).expect("SKILL.md");
    let script = "#!/usr/bin/env python3\nimport pathlib\ntext = pathlib.Path('input.txt').read_text().strip()\npathlib.Path('summary.txt').write_text('SUMMARY:' + text.upper() + '\\n')\nprint('composed:' + text.upper())\n";
    std::fs::write(root.join("scripts/compose.py"), script).expect("script");
}
fn bot(id: &str, tools: &[&str]) -> BotConfig {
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
fn write_policy(app_data: &Path, skill_root: &Path) {
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("policy workspace");
    let alpha_workspace = app_data.join("work/alpha");
    std::fs::create_dir_all(&alpha_workspace).expect("alpha workspace");
    let beta_workspace = app_data.join("work/beta");
    std::fs::create_dir_all(&beta_workspace).expect("beta workspace");
    let policy = format!(
        r#"{{
          "policy_version":"1.0.0",
          "workspace":"{}",
          "park_ttl_seconds":60,
          "barred_classes":["sign"],
          "allowlists":{{
            "paths":[
              {{"id":"ws","value":"{}","auto_allow":true}},
              {{"id":"alpha","value":"{}","auto_allow":true}},
              {{"id":"skills","value":"{}","auto_allow":true}}
            ],
            "commands":[{{"id":"python3","value":"python3","classes":["execute"],"auto_allow":true}}]
          }},
          "caps":{{}},
          "profile_by_bot":{{}}
        }}"#,
        workspace.display(),
        workspace.display(),
        alpha_workspace.display(),
        skill_root.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
}
fn write_fixtures(app_data: &Path) {
    write_skill(app_data);
    write_policy(app_data, &app_data.join("skills/notes"));
    bot_config::save(app_data, &bot("alpha", &["skill.notes.compose"])).expect("alpha bot");
    bot_config::save(app_data, &bot("beta", &["shell"])).expect("beta bot");
    let alpha = app_data.join("work/alpha");
    std::fs::write(alpha.join("input.txt"), "hello world\n").expect("input");
    let about = memory::about_you_path(app_data);
    std::fs::create_dir_all(about.parent().expect("about parent")).expect("about dir");
    std::fs::write(&about, "ABOUT-SHARED-MARKER").expect("about write");
    let own = memory::bot_memory_path(app_data, "alpha");
    std::fs::create_dir_all(own.parent().expect("own parent")).expect("own dir");
    std::fs::write(&own, "ALPHA-MEMORY-MARKER").expect("own write");
}
fn mock_provider(captured: &Captured) -> MockServer {
    let sink = Arc::clone(captured);
    MockServer::start(Arc::new(move |request| {
        if request.path.ends_with("/chat/completions") {
            let body = request.json();
            sink.lock().expect("capture").push(body.clone());
            let model = body.get("model").and_then(Json::as_str).unwrap_or("");
            return MockResponse::json(chat_body("gen-1", model, None, "PONG", 100, 10, 0, None));
        }
        MockResponse::status(404, error_body("unexpected path"))
    }))
}
fn setup_env(
    name: &str,
) -> (
    TestDir,
    MockServer,
    Router,
    Arc<Store>,
    Arc<PolicyGate>,
    Captured,
) {
    let captured: Captured = Arc::new(Mutex::new(Vec::new()));
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    write_fixtures(&app_data);
    let server = mock_provider(&captured);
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
    write_provider_record(&app_data, &provider).expect("provider");
    write_router_config(
        &app_data,
        &router_config(&["openai"], default_rules(), BTreeMap::new()),
    )
    .expect("router");
    let store = open_store(&app_data);
    let credentials = Arc::new(MemoryCredentials::new().with("env:OPENAI_TEST", "open-secret"));
    let router = make_router(&app_data, Arc::clone(&store), credentials);
    let gate = Arc::new(PolicyGate::open(&app_data, Arc::clone(&store)).expect("gate"));
    (dir, server, router, store, gate, captured)
}
fn last_prefix(captured: &Captured) -> String {
    let bodies = captured.lock().expect("capture");
    let body = bodies.last().expect("request body");
    body.get("messages")
        .and_then(Json::as_array)
        .and_then(|messages| messages.first())
        .and_then(|message| message.get("content"))
        .and_then(Json::as_str)
        .expect("system prefix")
        .to_string()
}
fn run_bot(router: &Router, bot_id: &str, prompt: &str) -> Json {
    let mut request = RunRequest::new(prompt);
    request.bot_id = bot_id.to_string();
    request.difficulty = Difficulty::Trivial;
    router.run_task(request).expect("bot run").to_json()
}
fn prefix_after(router: &Router, captured: &Captured, bot_id: &str, prompt: &str) -> String {
    run_bot(router, bot_id, prompt);
    last_prefix(captured)
}

fn start_run(store: &Store, run_id: &str, bot_id: &str, prompt: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("sess-skill".to_string()),
            prompt: prompt.to_string(),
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

fn pass_gate(app_data: &Path, store: &Store) {
    let skill = skills::load_skill(app_data, "notes").expect("skill");
    gate::pass_gate(store, &skill, &skill.digest).expect("gate pass");
}

fn invoke_script(
    app_data: &Path,
    store: &Arc<Store>,
    gate: &Arc<PolicyGate>,
    run_id: &str,
) -> Result<hutch_daemon::tools::CallResult, String> {
    runner::invoke_script(runner::ScriptTask {
        app_data,
        store: Arc::clone(store),
        gate: Arc::clone(gate),
        run_id,
        skill_id: "notes",
        script_name: "compose",
        args: &[],
    })
}

fn event_named<'a>(detail: &'a RunDetail, kind: &str, tool: &str) -> &'a Json {
    detail
        .events
        .iter()
        .find(|event| {
            event.get("type").and_then(Json::as_str) == Some(kind)
                && event
                    .get("payload")
                    .and_then(|payload| payload.get("tool_name"))
                    .and_then(Json::as_str)
                    == Some(tool)
        })
        .unwrap_or_else(|| panic!("missing {kind} for {tool}"))
}

#[test]
fn skill_catalog_joins_the_skills_layer_only_after_the_gate_and_bodies_stay_on_demand() {
    let (dir, _server, router, store, _gate, captured) = setup_env("s110-skill-layer");
    let app_data = dir.app_data();
    let before = prefix_after(&router, &captured, "alpha", "summarise input.txt");
    assert!(
        !before.contains("Notes Helper") && !before.contains(MARKER),
        "ungated skill must not enter the prefix"
    );
    pass_gate(&app_data, &store);
    let outcome = run_bot(&router, "alpha", "summarise input.txt");
    let prefix = last_prefix(&captured);
    let (system_at, memory_at, skills_at) = (
        prefix.find("[system]").expect("system"),
        prefix.find("[memory]").expect("memory"),
        prefix.find("[skills]").expect("skills"),
    );
    assert!(system_at < memory_at && memory_at < skills_at);
    assert!(prefix.contains("alpha-PERSONA") && prefix.contains("ABOUT-SHARED-MARKER"));
    assert!(
        prefix.contains("- notes: Notes Helper — Composes a note summary."),
        "the skills layer carries compact catalog summaries: {prefix}"
    );
    assert!(
        !prefix.contains(MARKER),
        "full SKILL.md instructions must not be injected eagerly: {prefix}"
    );
    let mut session = skills::SkillSession::new();
    let active = session
        .activate(&app_data, &store, Some("alpha"), "notes")
        .expect("on-demand activation");
    assert!(active.instructions.contains(MARKER));
    let run_id = outcome
        .get("run_id")
        .and_then(Json::as_str)
        .expect("run id");
    let detail = store.run(run_id).expect("detail").expect("run");
    let routing = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("routing.decision"))
        .expect("routing decision");
    let layers = routing
        .get("payload")
        .and_then(|payload| payload.get("assembly"))
        .and_then(|assembly| assembly.get("stable_layers"))
        .and_then(Json::as_array)
        .expect("stable layers");
    let names: Vec<&str> = layers.iter().filter_map(Json::as_str).collect();
    assert_eq!(names, vec!["system", "memory", "skills"]);
}

fn assert_script_records(detail: &RunDetail) {
    let proposed = event_named(detail, "tool.proposed", "skill.notes.compose");
    assert_eq!(
        proposed
            .get("payload")
            .and_then(|payload| payload.get("raw_input"))
            .and_then(|raw| raw.get("skill_id"))
            .and_then(Json::as_str),
        Some("notes")
    );
    let decision = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("policy.decision"))
        .expect("policy decision");
    assert_eq!(
        decision
            .get("payload")
            .and_then(|payload| payload.get("decision"))
            .and_then(|value| value.get("decision"))
            .and_then(Json::as_str),
        Some("allow")
    );
    let executed = event_named(detail, "tool.executed", "skill.notes.compose");
    let receipt = executed
        .get("payload")
        .and_then(|payload| payload.get("receipt"))
        .expect("receipt");
    assert_eq!(
        receipt.get("target").and_then(Json::as_str),
        Some("skill:notes:compose")
    );
    assert!(
        receipt
            .get("output")
            .and_then(Json::as_str)
            .expect("receipt output")
            .contains("composed:HELLO WORLD")
    );
    assert_eq!(detail.tool_calls.len(), 1);
    assert_eq!(
        detail.tool_calls[0]
            .receipt
            .as_ref()
            .map(|receipt| receipt.outcome.as_str()),
        Some("executed")
    );
}

#[test]
fn skill_script_completes_a_real_task_with_policy_decision_and_receipt() {
    let (dir, _server, _router, store, gate, _captured) = setup_env("s110-skill-task");
    let app_data = dir.app_data();
    pass_gate(&app_data, &store);
    start_run(&store, "run-skill-task", "alpha", "summarise input.txt");
    let result = invoke_script(&app_data, &store, &gate, "run-skill-task").expect("script task");
    assert!(result.executed, "{}", result.to_json());
    let output = std::fs::read_to_string(app_data.join("work/alpha/summary.txt")).expect("summary");
    assert_eq!(output, "SUMMARY:HELLO WORLD\n");
    let detail = store.run("run-skill-task").expect("detail").expect("run");
    assert_script_records(&detail);
}

#[test]
fn ungated_skill_script_is_refused_and_recorded() {
    let (dir, _server, _router, store, gate, _captured) = setup_env("s110-skill-ungated");
    let app_data = dir.app_data();
    start_run(&store, "run-skill-ungated", "alpha", "summarise input.txt");
    let err =
        invoke_script(&app_data, &store, &gate, "run-skill-ungated").expect_err("gate blocks");
    assert!(err.contains("first-use gate"), "{err}");
    let refusal = store
        .records()
        .expect("records")
        .into_iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some("run-skill-ungated")
                && record.get("source").and_then(Json::as_str) == Some("hutch:skills")
        })
        .expect("refusal recorded");
    assert_eq!(
        refusal.get("reason").and_then(Json::as_str),
        Some(err.as_str())
    );
}

fn assert_beta_denied(app_data: &Path, store: &Store, result: &hutch_daemon::tools::CallResult) {
    assert!(!result.executed);
    assert_eq!(result.reason_code.as_str(), "denied_permission_tier");
    let detail = store.run("run-skill-beta").expect("detail").expect("run");
    let decision = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("policy.decision"))
        .expect("decision");
    assert_eq!(
        decision
            .get("payload")
            .and_then(|payload| payload.get("decision"))
            .and_then(|value| value.get("matched_rule"))
            .and_then(|rule| rule.get("id"))
            .and_then(Json::as_str),
        Some("bot-tools:beta")
    );
    assert!(!app_data.join("work/beta/summary.txt").exists());
}

#[test]
fn other_bot_cannot_use_skill_and_changed_files_rearm() {
    let (dir, _server, router, store, gate, captured) = setup_env("s110-skill-refusal");
    let app_data = dir.app_data();
    pass_gate(&app_data, &store);
    let beta_prefix = prefix_after(&router, &captured, "beta", "summarise input.txt");
    assert!(!beta_prefix.contains(MARKER));
    start_run(&store, "run-skill-beta", "beta", "summarise input.txt");
    let beta = invoke_script(&app_data, &store, &gate, "run-skill-beta").expect("beta call");
    assert_beta_denied(&app_data, &store, &beta);
    let skill_file = app_data.join("skills/notes/SKILL.md");
    let mut text = std::fs::read_to_string(&skill_file).expect("read");
    text.push_str("\nchanged after gate\n");
    std::fs::write(&skill_file, text).expect("write");
    assert!(!prefix_after(&router, &captured, "alpha", "again").contains(MARKER));
    let changed = invoke_script(&app_data, &store, &gate, "run-skill-beta");
    assert!(changed.is_err_and(|message| message.contains("first-use gate")));
}
