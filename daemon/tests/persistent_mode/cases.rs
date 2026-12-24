use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::{ProviderKind, RouterConfig, Tier, write_provider_record};
use hutch_daemon::store::{RunDetail, Store};
use hutch_daemon::supervisor::{Supervisor, paths};

use crate::harness_support::{TestDir, config, pin_for, write_fake};
use crate::provider_support::*;
use crate::support::*;

#[test]
fn persistent_run_iterates_to_a_verified_result_with_chaining() {
    let server = responses_server();
    let base = server.url().to_string();
    let harness = Harness::new(
        "persistent-verified",
        Options {
            base: &base,
            marker: Some("done.marker"),
            pass_on_turn: 2,
            cancel_mode: false,
            caps: r#"{"per_run_usd": 0.5}"#,
        },
    );
    let body = json::parse(
        r#"{"prompt":"Finish the task.","bot_id":"default","persistent":true,"verification":{"checks":[{"kind":"file_exists","path":"done.marker"}],"max_steps":4}}"#,
    )
    .expect("json");
    let (status, created) = start_run(harness.port, &body, "persistent-verified-1");
    assert_eq!(status, 201, "{created}");
    let run_id = created.get("id").and_then(Json::as_str).expect("id");
    let detail = wait_terminal(&harness.app_data, run_id);
    assert_verified_persistent(&detail);
    assert_responses_chaining(&server);
}

fn assert_verified_persistent(detail: &RunDetail) {
    assert_eq!(detail.run.state, "completed", "{:?}", detail.unmapped);
    assert_eq!(detail.run.stop_reason.as_deref(), Some("end_turn"));
    assert_eq!(detail.run.execution_mode, "persistent");
    assert_eq!(
        detail
            .run
            .verification
            .as_ref()
            .and_then(|value| value.get("verified"))
            .and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(events_of(detail, "persistent.step").len(), 2);
    let checks = events_of(detail, "verification.check");
    assert_eq!(checks.len(), 2);
    assert_eq!(at(checks[0], &["payload", "passed"]).as_bool(), Some(false));
    assert_eq!(at(checks[1], &["payload", "passed"]).as_bool(), Some(true));
    let started = events_of(detail, "run.started");
    assert_eq!(
        at(started[0], &["payload", "execution_mode"]).as_str(),
        Some("persistent")
    );
    assert_eq!(
        at(started[0], &["payload", "persistent", "state_chaining"]).as_str(),
        Some("previous_response_id")
    );
}

fn assert_responses_chaining(server: &MockServer) {
    let requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/responses"))
        .collect();
    assert_eq!(
        requests.len(),
        2,
        "one Responses request per persistent turn"
    );
    let first = requests[0].json();
    assert_eq!(first.get("store").and_then(Json::as_bool), Some(true));
    assert!(first.get("previous_response_id").is_none());
    assert_eq!(
        first.get("instructions").and_then(Json::as_str),
        Some("Be careful.")
    );
    assert_eq!(first.get("model").and_then(Json::as_str), Some("gpt-5.1"));
    let second = requests[1].json();
    assert_eq!(
        second.get("previous_response_id").and_then(Json::as_str),
        Some("resp-1")
    );
    assert_eq!(
        second.get("instructions").and_then(Json::as_str),
        Some("Be careful.")
    );
}

#[test]
fn unsupported_models_and_private_runs_are_rejected_before_spend() {
    let (dir, app_data, channel) = rejection_channel("persistent-reject");
    let port = channel.port();
    let (status, body) = start_run(
        port,
        &json::parse(r#"{"prompt":"work","bot_id":"default","persistent":true}"#).expect("json"),
        "persistent-unsupported-1",
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("persistent_not_supported")
    );
    let (status, body) = start_run(
        port,
        &json::parse(r#"{"prompt":"work","bot_id":"default","private":true,"persistent":true}"#)
            .expect("json"),
        "persistent-private-1",
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("private_persistent_not_supported")
    );
    let store = Store::open(paths::transcript_path(&app_data)).expect("store");
    assert!(store.runs_page(None, 10).expect("runs").is_empty());
    channel.shutdown();
    channel.wait();
    let _ = &dir;
}

fn rejection_channel(name: &str) -> (TestDir, std::path::PathBuf, Channel) {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    crate::provider_support::write_policy(
        &app_data,
        &app_data.join("workspace"),
        r#"{"per_run_usd": 0.5}"#,
    );
    let model = crate::provider_support::model(
        "gpt-4.1",
        Tier::Balanced,
        100_000,
        0.000001,
        0.000002,
        &["tools"],
        &["openai_functions"],
    );
    let provider = provider_with_base("openai", ProviderKind::OpenAi, "http://127.0.0.1:9", model);
    write_provider_record(&app_data, &provider).expect("provider");
    let router = RouterConfig {
        contract_version: hutch_daemon::provider::CONTRACT_VERSION.to_string(),
        provider_order: vec!["openai".to_string()],
        difficulty_rules: default_rules(),
        bots: BTreeMap::new(),
        pinned_notes: BTreeMap::new(),
        intent_checker: None,
    };
    hutch_daemon::provider::write_router_config(&app_data, &router).expect("router");
    let script = FAKE_ACP
        .replace("__MARKER__", "None")
        .replace("__PASS_ON_TURN__", "99")
        .replace("__CANCEL_MODE__", "False");
    let fake = write_fake(dir.path(), "noop-acp", &script);
    let pin = pin_for(&fake, "0.9.0", "reject");
    let mut settings = config(app_data.clone(), Some(fake), pin, Duration::from_secs(2));
    settings.credential_store = Some(Arc::new(
        MemoryCredentials::new().with("env:OPENAI_TEST", "open-secret"),
    ));
    let mut supervisor = Supervisor::new(settings).expect("supervisor");
    supervisor.start().expect("start");
    let channel = Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: TOKEN.to_string(),
            provider: "openai".to_string(),
            model: "gpt-4.1".to_string(),
        },
    )
    .expect("channel");
    (dir, app_data, channel)
}

#[test]
fn persistent_loop_stops_at_the_step_cap_and_reports_unverified() {
    let server = responses_server();
    let base = server.url().to_string();
    let harness = Harness::new(
        "persistent-max-steps",
        Options {
            base: &base,
            marker: None,
            pass_on_turn: 99,
            cancel_mode: false,
            caps: r#"{"per_run_usd": 0.5}"#,
        },
    );
    let body = json::parse(
        r#"{"prompt":"Loop.","bot_id":"default","persistent":true,"verification":{"checks":[{"kind":"command","argv":["false"]}],"max_steps":2}}"#,
    )
    .expect("json");
    let (status, created) = start_run(harness.port, &body, "persistent-max-steps-1");
    assert_eq!(status, 201, "{created}");
    let run_id = created.get("id").and_then(Json::as_str).expect("id");
    let detail = wait_terminal(&harness.app_data, run_id);
    assert_eq!(detail.run.state, "completed");
    assert_eq!(detail.run.stop_reason.as_deref(), Some("end_turn"));
    assert_eq!(
        detail
            .run
            .verification
            .as_ref()
            .and_then(|value| value.get("verified"))
            .and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(events_of(&detail, "persistent.step").len(), 2);
    assert_eq!(events_of(&detail, "verification.check").len(), 2);
}

#[test]
fn persistent_loop_stops_before_continuation_when_the_spend_cap_is_reached() {
    let server = responses_server();
    let base = server.url().to_string();
    let harness = Harness::new(
        "persistent-budget",
        Options {
            base: &base,
            marker: None,
            pass_on_turn: 99,
            cancel_mode: false,
            caps: r#"{"per_run_usd": 0.0000001}"#,
        },
    );
    let body = json::parse(
        r#"{"prompt":"Spend.","bot_id":"default","persistent":true,"verification":{"checks":[{"kind":"command","argv":["false"]}],"max_steps":5}}"#,
    )
    .expect("json");
    let (status, created) = start_run(harness.port, &body, "persistent-budget-1");
    assert_eq!(status, 201, "{created}");
    let run_id = created.get("id").and_then(Json::as_str).expect("id");
    let detail = wait_terminal(&harness.app_data, run_id);
    assert_eq!(detail.run.stop_reason.as_deref(), Some("budget_exhausted"));
    assert_eq!(events_of(&detail, "persistent.step").len(), 1);
    let ended = events_of(&detail, "run.ended");
    assert_eq!(
        at(ended[0], &["payload", "stop_reason"]).as_str(),
        Some("budget_exhausted")
    );
}

#[test]
fn cancelling_mid_run_ends_cancelled_without_continuation() {
    let harness = Harness::new(
        "persistent-cancel",
        Options {
            base: "http://127.0.0.1:9",
            marker: None,
            pass_on_turn: 99,
            cancel_mode: true,
            caps: r#"{"per_run_usd": 0.5}"#,
        },
    );
    let body = json::parse(
        r#"{"prompt":"Wait.","bot_id":"default","persistent":true,"verification":{"checks":[{"kind":"command","argv":["false"]}],"max_steps":4}}"#,
    )
    .expect("json");
    let (status, created) = start_run(harness.port, &body, "persistent-cancel-1");
    assert_eq!(status, 201, "{created}");
    let run_id = created.get("id").and_then(Json::as_str).expect("id");
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let (_, body) = call(harness.port, "GET", &format!("/v1/runs/{run_id}"), &[], "");
        if json::parse(&body)
            .ok()
            .and_then(|value| {
                value
                    .get("state")
                    .and_then(Json::as_str)
                    .map(str::to_string)
            })
            .as_deref()
            == Some("running")
        {
            break;
        }
        assert!(Instant::now() < deadline, "run never started running");
        std::thread::sleep(Duration::from_millis(25));
    }
    let (status, body) = call(
        harness.port,
        "POST",
        &format!("/v1/runs/{run_id}/cancel"),
        &[],
        "{}",
    );
    assert_eq!(status, 202, "{body}");
    let detail = wait_terminal(&harness.app_data, run_id);
    assert_eq!(detail.run.state, "cancelled");
    assert_eq!(detail.run.stop_reason.as_deref(), Some("cancelled"));
    assert!(events_of(&detail, "verification.check").is_empty());
}

#[test]
fn persistent_session_exports_markdown_and_json_without_secrets() {
    let server = responses_server();
    let base = server.url().to_string();
    let harness = Harness::new(
        "persistent-export",
        Options {
            base: &base,
            marker: Some("done.marker"),
            pass_on_turn: 2,
            cancel_mode: false,
            caps: r#"{"per_run_usd": 0.5}"#,
        },
    );
    let prompt = format!("Finish the task using key {SECRET}.");
    let body = json::parse(&format!(
        r#"{{"prompt":{},"bot_id":"default","persistent":true,"verification":{{"checks":[{{"kind":"file_exists","path":"done.marker"}}],"max_steps":4}}}}"#,
        Json::string(&prompt)
    ))
    .expect("json");
    let (status, created) = start_run(harness.port, &body, "persistent-export-1");
    assert_eq!(status, 201, "{created}");
    let run_id = created.get("id").and_then(Json::as_str).expect("id");
    let detail = wait_terminal(&harness.app_data, run_id);
    assert_verified_persistent(&detail);
    assert!(detail.run.prompt.contains(SECRET));

    let markdown = export_persistent(harness.port, "markdown", run_id);
    let md = markdown.get("content").and_then(Json::as_str).expect("md");
    assert_persistent_markdown(md, run_id);
    let exported = export_persistent(harness.port, "json", run_id);
    let content = exported
        .get("content")
        .and_then(Json::as_str)
        .expect("json");
    assert_persistent_json(content);
}
