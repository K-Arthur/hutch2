use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::private::PrivateRuns;
use hutch_daemon::provider::{
    CredentialStore, ProviderKind, SecretReply, SecretRequest, SystemHttp, Tier,
    write_provider_record,
};
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::time::now_rfc3339;
use hutch_daemon::tools::{ProposedCall, ToolExecution, ToolHost};
use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::provider::{MemoryCredentials, model, open_store, provider_record, write_policy};
use crate::support::TestDir;

pub(crate) const SECRET: &str = "saved-secret-value-42";
pub(crate) const REF: &str = "env:SCRUB_TEST_KEY";

struct SavedFixture {
    _dir: TestDir,
    store: Arc<Store>,
    gate: Arc<PolicyGate>,
}

pub(crate) fn credentials() -> Arc<MemoryCredentials> {
    Arc::new(MemoryCredentials::new().with(REF, SECRET))
}

fn saved_fixture(name: &str, credentials: Arc<dyn CredentialStore>) -> SavedFixture {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    write_policy(&app_data, &app_data.join("workspace"), "{}");
    write_default_bot(&app_data);
    let provider = provider_record(
        "test",
        ProviderKind::OpenAi,
        "http://127.0.0.1:9/v1",
        REF,
        vec![model(
            "gpt-test",
            Tier::Balanced,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    write_provider_record(&app_data, &provider).expect("provider");
    let store = open_store(&app_data);
    start_run(&store, "run-scrub");
    let gate = Arc::new(
        PolicyGate::open_with_checker(
            &app_data,
            Arc::clone(&store),
            Arc::new(PrivateRuns::new()),
            Arc::new(SystemHttp),
            credentials,
        )
        .expect("gate"),
    );
    SavedFixture {
        _dir: dir,
        store,
        gate,
    }
}

fn write_default_bot(app_data: &std::path::Path) {
    let bot = hutch_daemon::bots::config::BotConfig {
        id: "default".to_string(),
        name: "Default".to_string(),
        face: "resident-default".to_string(),
        job_description: "test bot".to_string(),
        persona: "test persona".to_string(),
        tools: vec!["read_file".to_string()],
        workspace: "workspace".to_string(),
        schedule: hutch_daemon::bots::config::Schedule::Manual,
        triggers: Vec::new(),
        memory: hutch_daemon::bots::config::MemoryConfig::default(),
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: Vec::new(),
    };
    hutch_daemon::bots::config::save(app_data, &bot).expect("bot config");
}

pub(crate) fn start_run(store: &Store, run_id: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("sess-scrub".to_string()),
            prompt: "read notes".to_string(),
            bot_id: "default".to_string(),
            backend: "test".to_string(),
            provider: "test".to_string(),
            model: "gpt-test".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: now_rfc3339(),
        })
        .expect("start run");
}

fn read_call(run_id: &str, call_id: &str) -> ProposedCall {
    ProposedCall {
        run_id: run_id.to_string(),
        tool_call_id: call_id.to_string(),
        tool_name: "read_file".to_string(),
        source_ref: "hutch:test".to_string(),
        raw_input: Json::object(vec![("path", Json::string("notes.txt"))]),
        action: Action {
            class: ActionClass::Read,
            tool: "read_file".to_string(),
            target: Target {
                kind: TargetKind::Path,
                value: "notes.txt".to_string(),
                display: None,
            },
            intent: "read notes".to_string(),
            content_summary: None,
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: true,
        },
        summary: "read notes.txt".to_string(),
        receipt_target: "notes.txt".to_string(),
    }
}

fn completed(output: String) -> Result<ToolExecution, String> {
    Ok(ToolExecution {
        output,
        content: Vec::new(),
        status: "completed",
        command: None,
        target: Some("notes.txt".to_string()),
        costs: Vec::new(),
    })
}

fn assert_no_secret(store: &Store, secret: &str) {
    let text = Json::Array(store.records().expect("records")).to_string();
    assert!(!text.contains(secret), "record leaked secret: {text}");
}

#[test]
fn tool_result_with_saved_secret_is_redacted_in_result_and_records() {
    let fixture = saved_fixture("scrub-result", credentials());
    let host = ToolHost::new(Arc::clone(&fixture.store), Arc::clone(&fixture.gate));
    let result = host
        .run(&read_call("run-scrub", "call-1"), || {
            completed(format!("before {SECRET} after"))
        })
        .expect("tool run");
    assert!(result.executed);
    assert_eq!(result.output.as_deref(), Some("before [redacted] after"));
    let records = fixture.store.records().expect("records");
    let executed = records
        .iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("tool.executed"))
        .expect("tool.executed");
    let payload = executed.get("payload").expect("payload");
    assert_eq!(
        payload
            .get("result")
            .and_then(|result| result.get("output"))
            .and_then(Json::as_str),
        Some("before [redacted] after")
    );
    assert_eq!(
        payload
            .get("receipt")
            .and_then(|receipt| receipt.get("output"))
            .and_then(Json::as_str),
        Some("before [redacted] after")
    );
    assert_no_secret(&fixture.store, SECRET);
}

#[test]
fn ordinary_tool_result_passes_unchanged() {
    let fixture = saved_fixture("scrub-ordinary", credentials());
    let host = ToolHost::new(Arc::clone(&fixture.store), Arc::clone(&fixture.gate));
    let result = host
        .run(&read_call("run-scrub", "call-2"), || {
            completed("ordinary output".to_string())
        })
        .expect("tool run");
    assert_eq!(result.output.as_deref(), Some("ordinary output"));
    let detail = fixture
        .store
        .run("run-scrub")
        .expect("detail")
        .expect("run");
    let text = format!("{:?}", detail.events);
    assert!(text.contains("ordinary output"));
}

#[test]
fn tool_error_with_saved_secret_is_redacted() {
    let fixture = saved_fixture("scrub-error", credentials());
    let host = ToolHost::new(Arc::clone(&fixture.store), Arc::clone(&fixture.gate));
    let result = host
        .run(&read_call("run-scrub", "call-3"), || {
            Err(format!("tool failed with {SECRET}"))
        })
        .expect("tool run");
    assert_eq!(
        result.output.as_deref(),
        Some("tool failed with [redacted]")
    );
    assert_no_secret(&fixture.store, SECRET);
}

struct FailingCredentials;

impl CredentialStore for FailingCredentials {
    fn execute(&self, _request: SecretRequest) -> Result<SecretReply, String> {
        Err("credential backend unavailable".to_string())
    }
}

#[test]
fn unavailable_scrub_check_withholds_the_result() {
    let fixture = saved_fixture("scrub-withheld", Arc::new(FailingCredentials));
    let host = ToolHost::new(Arc::clone(&fixture.store), Arc::clone(&fixture.gate));
    let result = host
        .run(&read_call("run-scrub", "call-4"), || {
            completed("must not pass through".to_string())
        })
        .expect("tool run");
    assert_eq!(
        result.output.as_deref(),
        Some(hutch_daemon::scrub::WITHHELD)
    );
    let text = Json::Array(fixture.store.records().expect("records")).to_string();
    assert!(!text.contains("must not pass through"), "{text}");
    assert!(text.contains("tool result withheld"), "{text}");
}
