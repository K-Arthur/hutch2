use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::{GateOutcome, PolicyGate, bridge};
use hutch_daemon::private::PrivateRuns;
use hutch_daemon::provider::SystemHttp;
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::supervisor::paths;
use hutch_daemon::time::now_rfc3339;

use crate::base_support::TestDir;
use crate::setup::{
    ACTING_PROVIDER, checker_user_payload, prepare_app, records_with, start_checker,
    write_bot_config,
};

pub fn permission(tool: &str, summary: &str) -> bridge::AcpPermission {
    let params = Json::object(vec![
        ("sessionId", Json::string("sess-1")),
        (
            "options",
            Json::Array(vec![
                Json::object(vec![
                    ("optionId", Json::string("allow-once")),
                    ("kind", Json::string("allow_once")),
                ]),
                Json::object(vec![
                    ("optionId", Json::string("reject-once")),
                    ("kind", Json::string("reject_once")),
                ]),
            ]),
        ),
        (
            "toolCall",
            Json::object(vec![
                ("toolCallId", Json::string("approval-source-1")),
                ("rawInput", Json::object(vec![("tool", Json::string(tool))])),
                (
                    "content",
                    Json::Array(vec![Json::object(vec![(
                        "content",
                        Json::object(vec![("text", Json::string(summary))]),
                    )])]),
                ),
            ]),
        ),
    ]);
    bridge::parse_permission(&params).expect("permission")
}

pub struct DirectGate {
    _dir: TestDir,
    pub app_data: std::path::PathBuf,
    pub store: Arc<Store>,
    pub gate: Arc<PolicyGate>,
    pub server: crate::provider_support::MockServer,
}

pub fn direct_gate(name: &str, vote: &str, reason: &str) -> DirectGate {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    let (server, _script) = start_checker(vote, reason);
    let credentials = prepare_app(&app_data, &workspace, server.url());
    let store = Arc::new(Store::open(paths::transcript_path(&app_data)).expect("store"));
    let gate = Arc::new(
        PolicyGate::open_with_checker(
            &app_data,
            Arc::clone(&store),
            Arc::new(PrivateRuns::new()),
            Arc::new(SystemHttp),
            credentials,
        )
        .expect("policy gate"),
    );
    DirectGate {
        _dir: dir,
        app_data,
        store,
        gate,
        server,
    }
}

pub fn start_run(store: &Store, run_id: &str, prompt: &str, bot_id: &str, origin: &str) {
    store
        .start_run_from(
            RunStart {
                run_id: run_id.to_string(),
                session_id: Some("sess-1".to_string()),
                prompt: prompt.to_string(),
                bot_id: bot_id.to_string(),
                backend: "zeroclaw".to_string(),
                provider: ACTING_PROVIDER.to_string(),
                model: "vendor/executor".to_string(),
                routing_chain: Vec::new(),
                routing_index: 0,
                turn: 1,
                occurred_at: now_rfc3339(),
            },
            origin,
        )
        .expect("start run");
}

fn assert_checker_payload(
    fixture: &DirectGate,
    expected_intent: &str,
    expected_recipient: Option<&str>,
) -> Json {
    let requests = fixture.server.requests();
    assert_eq!(requests.len(), 1, "expected one checker call");
    let user = checker_user_payload(&requests[0]);
    assert_eq!(
        user.get("stated_intent").and_then(Json::as_str),
        Some(expected_intent)
    );
    if let Some(recipient) = expected_recipient {
        assert_eq!(
            user.get("recipients")
                .and_then(Json::as_array)
                .and_then(|items| items.first())
                .and_then(Json::as_str),
            Some(recipient)
        );
    }
    assert_eq!(
        user.get("action")
            .and_then(|action| action.get("class"))
            .and_then(Json::as_str),
        Some("send")
    );
    user
}

fn channel_fixture() -> (DirectGate, String) {
    let fixture = direct_gate("intent-channel-send", "flag", "unrequested extra step");
    write_bot_config(&fixture.app_data, "test", "channel test");
    let prompt = "User: please send me the invoice summary\n[New channel message]\nsummarise the invoice and reply";
    start_run(
        &fixture.store,
        "run-channel-1",
        prompt,
        "test",
        "channel:email",
    );
    let channel = Json::object(vec![
        ("channel", Json::string("email")),
        (
            "conversation_key",
            Json::string("email:paired@example.com:thread-1"),
        ),
        ("job_chat_id", Json::string("job-channel-1")),
        ("title", Json::string("Invoice summary")),
        ("message", Json::string("summarise the invoice and reply")),
        ("message_id", Json::string("m1@example.com")),
        ("sender", Json::string("paired@example.com")),
        ("action", Json::string("start")),
        (
            "target",
            Json::object(vec![
                ("chat_id", Json::string("sam@example.com")),
                ("message_id", Json::string("m1@example.com")),
                ("subject", Json::string("Invoice")),
                ("references", Json::Array(vec![])),
            ]),
        ),
    ]);
    fixture
        .store
        .append_unmapped("run-channel-1", "hutch:channel", "channel message", channel)
        .expect("channel record");
    (fixture, prompt.to_string())
}

fn assert_channel_records(records: &[Json], approval: &Json) {
    let decisions = records
        .iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some("run-channel-1")
                && record.get("type").and_then(Json::as_str) == Some("policy.decision")
        })
        .collect::<Vec<_>>();
    assert_eq!(decisions.len(), 1);
    assert_eq!(
        decisions[0]
            .get("payload")
            .and_then(|payload| payload.get("decision"))
            .and_then(|decision| decision.get("reason_code"))
            .and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    let flags = records_with(records, "hutch:intent", "intent flag");
    assert_eq!(flags.len(), 1);
    assert_eq!(
        flags[0]
            .get("raw")
            .and_then(|raw| raw.get("approval_id"))
            .and_then(Json::as_str),
        Some(
            approval
                .get("id")
                .and_then(Json::as_str)
                .expect("approval id")
        )
    );
}

#[test]
fn channel_started_send_uses_the_channel_conversation_and_real_recipient() {
    let (fixture, prompt) = channel_fixture();
    let parsed = permission(
        "http_request",
        "method: POST, url: http://127.0.0.1:8080/send, content: invoice summary and extra note",
    );
    let outcome = fixture
        .gate
        .evaluate(&parsed, "run-channel-1", &now_rfc3339())
        .expect("evaluate");
    let GateOutcome::Parked { decision, approval } = outcome else {
        panic!("a flagged channel send must park");
    };
    assert_eq!(decision.decision.as_str(), "park");
    assert_eq!(decision.reason_code.as_str(), "park_intent_mismatch");
    assert_eq!(
        approval.policy_reason.as_deref(),
        Some("park_intent_mismatch")
    );
    assert_eq!(
        approval.intent_flag.as_deref(),
        Some("unrequested extra step")
    );
    let user = assert_checker_payload(&fixture, &prompt, Some("sam@example.com"));
    assert!(
        user.get("content")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("invoice summary")
    );
    let records = fixture.store.records().expect("records");
    assert_channel_records(&records, &approval.to_json());
}

fn run_standing_intent_case(name: &str, origin: &str, prompt_suffix: &str) {
    let fixture = direct_gate(name, "flag", "wider than the standing instruction");
    let job = "watch the inbox and only summarise new mail";
    write_bot_config(&fixture.app_data, "alpha", job);
    let prompt = format!("{job}{prompt_suffix}");
    start_run(&fixture.store, "run-standing-1", &prompt, "alpha", origin);
    let parsed = permission(
        "http_request",
        "method: POST, url: http://127.0.0.1:8080/send, content: summarise and also delete the old mail, to: sam@example.com",
    );
    let outcome = fixture
        .gate
        .evaluate(&parsed, "run-standing-1", &now_rfc3339())
        .expect("evaluate");
    let GateOutcome::Parked { decision, approval } = outcome else {
        panic!("a flagged standing-instruction action must park");
    };
    assert_eq!(decision.decision.as_str(), "park");
    assert_eq!(decision.reason_code.as_str(), "park_intent_mismatch");
    assert_eq!(
        approval.intent_flag.as_deref(),
        Some("wider than the standing instruction")
    );
    let user = assert_checker_payload(&fixture, job, Some("sam@example.com"));
    assert!(
        user.get("content")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("delete the old mail")
    );
    assert!(
        !user
            .get("stated_intent")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("Triggered event")
    );
}

#[test]
fn event_triggered_and_watcher_woken_runs_use_the_standing_instruction() {
    run_standing_intent_case(
        "intent-event-trigger",
        "trigger:alpha:0",
        "\n\nTriggered event:\n{\"kind\":\"file_change\",\"path\":\"inbox/msg.eml\"}",
    );
    run_standing_intent_case(
        "intent-watcher-trigger",
        "trigger:watch:alpha:watched-docs",
        "\n\nTriggered event:\n{\"kind\":\"watch\",\"changed_count\":2}",
    );
}
