#[path = "support/mod.rs"]
mod base_support;
#[path = "coding_lane/checks.rs"]
mod checks;
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "coding_lane/support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::sha256;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Pin, Supervisor, paths};

use crate::base_support::{TestDir, config as base_config};
use crate::checks::{
    acp_counts, event_of, events, opencode_acp_processes, run_id, run_tests, trace_lines, unmapped,
    wait_gone,
};
use crate::support::{
    BOT, CALCULATOR_BUGGY, CALCULATOR_FIXED, CALCULATOR_TEST, MODEL, TOKEN, call, get,
};

const PROMPT: &str = "The test is failing. Find and fix the bug in calculator.py so the test passes. Do not modify test_calculator.py. Work only inside this repository. Run the test to verify the fix.";

#[test]
#[ignore = "real OpenCode S0.5 replay: run manually with --ignored"]
fn s0_5_planted_bug_replay_lands_as_diff_artifact() {
    let opencode = opencode_binary();
    let before_processes = opencode_acp_processes();
    let dir = TestDir::new("coding-real-s05");
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    prepare_workspace(&workspace);
    support::setup_app_files(&app_data, &workspace, "keychain:hutch-s0.1/openrouter");
    assert!(
        !run_tests(&workspace),
        "the planted bug did not fail before"
    );
    let before_calc = std::fs::read(workspace.join("calculator.py")).expect("before");
    let before_test = std::fs::read(workspace.join("test_calculator.py")).expect("test before");
    let (channel, port) = open_channel(app_data.clone(), opencode);
    let run_id = start_real_run(port);
    let terminal = wait_terminal(port, &run_id, Duration::from_secs(300));
    assert!(
        run_tests(&workspace),
        "the fixed workspace test did not pass"
    );
    assert_workspace_fixed(&workspace, &before_test);
    let records = Store::open(paths::transcript_path(&app_data))
        .expect("store")
        .records()
        .expect("records");
    let summary = assert_transcript(&terminal, &app_data, &run_id);
    assert_binding_and_config(&records, &run_id);
    assert_artifact(&port, &app_data, &run_id, &records, &summary, &before_calc);
    let pid = binding_pid(&records, &run_id);
    wait_gone(pid);
    assert_eq!(opencode_acp_processes(), before_processes);
    let calc_hash = sha256::sha256_file(&workspace.join("calculator.py")).expect("hash");
    println!(
        "REAL_S05_PROOF run_id={run_id} raw_acp={} summary_chars={} calculator_sha256={calc_hash} pre_test_failed=true post_test_passed=true processes_clean=true",
        trace_lines(&app_data, &run_id),
        summary.len()
    );
    channel.shutdown();
    channel.wait();
}

fn prepare_workspace(workspace: &Path) {
    std::fs::create_dir_all(workspace).expect("workspace");
    std::fs::write(workspace.join("calculator.py"), CALCULATOR_BUGGY).expect("calculator");
    std::fs::write(workspace.join("test_calculator.py"), CALCULATOR_TEST).expect("test");
}

fn open_channel(app_data: PathBuf, opencode: PathBuf) -> (Channel, u16) {
    let mut settings = base_config(
        app_data,
        None,
        Pin::zeroclaw_spike(),
        Duration::from_secs(2),
    );
    settings.coding_binary = Some(opencode);
    settings.coding_start_timeout = Duration::from_secs(20);
    settings.coding_turn_timeout = Duration::from_secs(300);
    settings.coding_teardown_timeout = Duration::from_secs(5);
    let supervisor = Supervisor::new(settings).expect("supervisor");
    let channel = Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: TOKEN.to_string(),
            provider: "openrouter".to_string(),
            model: MODEL.to_string(),
        },
    )
    .expect("channel");
    let port = channel.port();
    (channel, port)
}

fn start_real_run(port: u16) -> String {
    let body = Json::object(vec![
        ("prompt", Json::string(PROMPT)),
        ("bot_id", Json::string(BOT)),
        ("chat_id", Json::string("chat-s05-real")),
    ]);
    let (status, response) = call(
        port,
        "POST",
        "/v1/coding/runs",
        Some(&[("Idempotency-Key", "idem-real-s05-1")]),
        &body.to_string(),
    );
    assert_eq!(status, 201, "{response}");
    let run = json::parse(&response).expect("run json");
    run_id(&run)
}

fn assert_workspace_fixed(workspace: &Path, before_test: &[u8]) {
    assert_eq!(
        std::fs::read(workspace.join("calculator.py")).expect("after"),
        CALCULATOR_FIXED.as_bytes()
    );
    assert_eq!(
        std::fs::read(workspace.join("test_calculator.py")).expect("test after"),
        before_test
    );
}

fn assert_transcript(terminal: &Json, app_data: &Path, run_id: &str) -> String {
    assert_eq!(crate::support::run_state(terminal), "completed");
    let events_list = events(terminal);
    let started = event_of(&events_list, "run.started").expect("run.started");
    assert_eq!(
        started
            .get("payload")
            .and_then(|payload| payload.get("backend"))
            .and_then(Json::as_str),
        Some("opencode")
    );
    let proposed = event_of(&events_list, "tool.proposed").expect("tool.proposed");
    assert_eq!(
        proposed
            .get("payload")
            .and_then(|payload| payload.get("args_source"))
            .and_then(Json::as_str),
        Some("tool_call+tool_call_update")
    );
    let ended = event_of(&events_list, "run.ended").expect("run.ended");
    let summary = ended
        .get("payload")
        .and_then(|payload| payload.get("content"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    assert!(!summary.trim().is_empty(), "session summary is empty");
    let policy = event_of(&events_list, "policy.decision").expect("policy.decision");
    assert_eq!(
        policy
            .get("payload")
            .and_then(|payload| payload.get("decision"))
            .and_then(|decision| decision.get("reason_code"))
            .and_then(Json::as_str),
        Some("allowed_by_allowlist")
    );
    let (acp_events, acp_unmapped) = acp_counts(terminal);
    let raw = trace_lines(app_data, run_id);
    assert_eq!(raw, acp_events + acp_unmapped, "lossless accounting failed");
    let permissions = permission_requests(terminal);
    assert!(permissions > 0, "real OpenCode did not ask");
    assert!(event_of(&events_list, "budget.tick").is_some());
    assert!(event_of(&events_list, "routing.decision").is_some());
    assert!(event_of(&events_list, "tool.proposed").is_some());
    assert!(event_of(&events_list, "tool.executed").is_some());
    let ticks = events_list
        .iter()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .count();
    println!(
        "REAL_S05_TRANSCRIPT raw_acp_lines={raw} acp_events={acp_events} acp_unmapped={acp_unmapped} permission_requests={permissions} budget_ticks={ticks} policy_reason=allowed_by_allowlist summary={:?}",
        summary.trim()
    );
    summary
}

fn permission_requests(terminal: &Json) -> usize {
    unmapped(terminal)
        .iter()
        .filter(|record| {
            record
                .get("raw")
                .and_then(|raw| raw.get("method"))
                .and_then(Json::as_str)
                == Some("session/request_permission")
        })
        .count()
}

fn assert_binding_and_config(records: &[Json], run_id: &str) {
    let binding = binding_record(records, run_id);
    assert_eq!(
        binding.get("chat_id").and_then(Json::as_str),
        Some("chat-s05-real")
    );
    assert_asking_config(binding);
}

fn assert_asking_config(binding: &Json) {
    let config_path = binding
        .get("config_path")
        .and_then(Json::as_str)
        .expect("config path");
    assert_eq!(
        sha256::sha256_file(Path::new(config_path)).expect("hash"),
        binding
            .get("config_sha256")
            .and_then(Json::as_str)
            .expect("hash")
    );
    let config = json::parse(&std::fs::read_to_string(config_path).expect("config")).expect("json");
    for key in [
        "edit",
        "bash",
        "webfetch",
        "external_directory",
        "doom_loop",
    ] {
        assert_eq!(
            config
                .get("permission")
                .and_then(|permission| permission.get(key))
                .and_then(Json::as_str),
            Some("ask")
        );
    }
    println!(
        "REAL_S05_CONFIG config_path={config_path} config_sha256={} permissions=edit:ask,bash:ask,webfetch:ask,external_directory:ask,doom_loop:ask",
        binding
            .get("config_sha256")
            .and_then(Json::as_str)
            .unwrap_or("")
    );
}

fn assert_artifact(
    port: &u16,
    app_data: &Path,
    run_id: &str,
    records: &[Json],
    summary: &str,
    before_calc: &[u8],
) {
    let artifact = get(*port, &format!("/v1/coding/runs/{run_id}/diff"));
    assert_eq!(
        artifact.get("state").and_then(Json::as_str),
        Some("applied")
    );
    let calc = calculator_change(&artifact);
    assert_eq!(calc.get("added").and_then(Json::as_u32), Some(1));
    assert_eq!(calc.get("removed").and_then(Json::as_u32), Some(1));
    let hunks = calc.get("hunks").and_then(Json::as_array).expect("hunks");
    assert!(!hunks.is_empty());
    let baseline = std::fs::read(
        app_data
            .join("coding/runs")
            .join(run_id)
            .join("baseline/calculator.py"),
    )
    .expect("baseline");
    assert_eq!(baseline, before_calc);
    assert_eq!(
        artifact.get("summary").and_then(Json::as_str),
        Some(summary)
    );
    assert!(records.iter().any(|record| {
        record.get("run_id").and_then(Json::as_str) == Some(run_id)
            && record.get("source").and_then(Json::as_str) == Some("hutch:coding")
            && record
                .get("raw")
                .and_then(|raw| raw.get("artifact_kind"))
                .and_then(Json::as_str)
                == Some("coding_diff")
    }));
    println!(
        "REAL_S05_ARTIFACT artifact_id={} state=applied files=calculator.py change=modified added=1 removed=1 hunks={} baseline_matches_before=true",
        artifact
            .get("artifact_id")
            .and_then(Json::as_str)
            .unwrap_or(""),
        hunks.len()
    );
}

fn calculator_change(artifact: &Json) -> &Json {
    artifact
        .get("files")
        .and_then(Json::as_array)
        .expect("files")
        .iter()
        .find(|file| {
            file.get("display_path")
                .and_then(Json::as_str)
                .is_some_and(|path| path.ends_with("calculator.py"))
        })
        .expect("calculator change")
}

fn binding_record<'a>(records: &'a [Json], run_id: &str) -> &'a Json {
    records
        .iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("source").and_then(Json::as_str) == Some("hutch:coding")
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("binding_kind"))
                    .and_then(Json::as_str)
                    == Some("coding_run_binding")
        })
        .and_then(|record| record.get("raw"))
        .expect("binding")
}

fn binding_pid(records: &[Json], run_id: &str) -> u32 {
    binding_record(records, run_id)
        .get("pid")
        .and_then(Json::as_u32)
        .expect("pid")
}

fn opencode_binary() -> PathBuf {
    if let Ok(value) = std::env::var("HUTCH_OPENCODE_BIN")
        && !value.is_empty()
    {
        return PathBuf::from(value);
    }
    PathBuf::from("/home/karthur/.opencode/bin/opencode")
}

fn detail(port: u16, run_id: &str) -> Json {
    get(port, &format!("/v1/runs/{run_id}/detail"))
}

fn wait_terminal(port: u16, run_id: &str, timeout: Duration) -> Json {
    let deadline = Instant::now() + timeout;
    loop {
        let value = detail(port, run_id);
        if value
            .get("run")
            .and_then(|run| run.get("terminal"))
            .and_then(Json::as_bool)
            == Some(true)
        {
            return value;
        }
        if Instant::now() >= deadline {
            panic!("real coding run {run_id} did not terminate: {value}");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
