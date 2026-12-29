//! Real coding-engine integration proof (ignored; run manually).
//!
//! Uses the installed `opencode` or `command-code` binary with the operator's
//! real local authentication against a real repository supplied through
//! `HUTCH_CODING_REAL_REPO`. It creates a real file through the engine, lets
//! Hutch's policy/approval queue authorise it, verifies the file, Git diff,
//! mode switch, restart + `session/load` resume and cancellation. No fake ACP
//! server or fixture is used.

#[path = "support/mod.rs"]
mod base_support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base_support::coding_real::{
    add_and_trust, call_json, create_session, get_json, open_channel, request, run_state, wait_run,
    write_policy,
};
use hutch_daemon::json::{self, Json};

#[test]
#[ignore = "real OpenCode/Command Code binaries and a real repo: run manually"]
fn real_coding_workspace_file_edit_through_policy() {
    let repo = std::env::var("HUTCH_CODING_REAL_REPO")
        .expect("set HUTCH_CODING_REAL_REPO to an existing local repository");
    let engine =
        std::env::var("HUTCH_CODING_REAL_ENGINE").unwrap_or_else(|_| "opencode".to_string());
    let auth_mode =
        std::env::var("HUTCH_CODING_REAL_AUTH").unwrap_or_else(|_| "external".to_string());
    let _ = std::fs::remove_file(PathBuf::from(&repo).join("coding-e2e-probe.txt"));
    let dir = base_support::TestDir::new("coding-workspace-real");
    let app_data = dir.app_data();
    std::fs::create_dir_all(&app_data).expect("app data");
    write_policy(&app_data, Path::new(&repo));
    let (channel, port) = open_channel(app_data.clone());
    let workspace = add_and_trust(port, Path::new(&repo));
    let workspace_id = workspace
        .get("id")
        .and_then(Json::as_str)
        .expect("workspace id")
        .to_string();
    print_probe(port, &engine);
    let (session_id, run_id) = prove_file_edit(port, &repo, &engine, &auth_mode, &workspace_id);
    prove_modes(port, &session_id);
    channel.shutdown();
    channel.wait();
    let (restart, restart_port) = open_channel(app_data.clone());
    prove_resume_cancel(restart_port, &session_id, &run_id, &engine, &auth_mode);
    restart.shutdown();
    restart.wait();
}

fn print_probe(port: u16, engine: &str) {
    let path = format!("/v1/coding/engines/{engine}/probe");
    let probe = call_json(port, "POST", &path, None);
    assert_eq!(
        probe.get("ok").and_then(Json::as_bool),
        Some(true),
        "probe: {probe}"
    );
    println!(
        "REAL_CODING_PROBE engine={engine} ok=true agent={}",
        probe
            .get("capabilities")
            .and_then(|c| c.get("agent_version"))
            .and_then(Json::as_str)
            .unwrap_or("?")
    );
}

fn prove_file_edit(
    port: u16,
    repo: &str,
    engine: &str,
    auth_mode: &str,
    workspace_id: &str,
) -> (String, String) {
    let session = create_session(port, workspace_id, engine, auth_mode);
    let session_id = session
        .get("session_id")
        .and_then(Json::as_str)
        .expect("session id")
        .to_string();
    let prompt = "Create a new file named `coding-e2e-probe.txt` in the repository root containing the single word `hello`. Use your file tools, do not modify other files, then stop.";
    let path = format!("/v1/coding/sessions/{session_id}/messages");
    let (status, text) = request(
        port,
        "POST",
        &path,
        Some(&Json::object(vec![("prompt", Json::string(prompt))])),
    );
    assert_eq!(status, 202, "send prompt: {text}");
    let run = json::parse(&text).expect("run");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    let detail = wait_run(port, &run_id, Duration::from_secs(300));
    assert_eq!(run_state(&detail), "completed", "run detail: {detail}");
    let probe_file = PathBuf::from(repo).join("coding-e2e-probe.txt");
    let contents = std::fs::read_to_string(&probe_file).expect("engine did not create the file");
    assert!(contents.contains("hello"), "file contents: {contents}");
    let changes = get_json(port, &format!("/v1/coding/sessions/{session_id}/changes"));
    let files = changes.get("files").and_then(Json::as_array).unwrap_or(&[]);
    let found = files
        .iter()
        .any(|file| file.get("path").and_then(Json::as_str) == Some("coding-e2e-probe.txt"));
    assert!(found, "changes missing new file: {changes}");
    (session_id, run_id)
}

fn prove_modes(port: u16, session_id: &str) {
    let path = format!("/v1/coding/sessions/{session_id}/mode");
    let plan = Json::object(vec![("mode", Json::string("plan"))]);
    let planned = call_json(port, "POST", &path, Some(&plan));
    assert_eq!(planned.get("mode").and_then(Json::as_str), Some("plan"));
    let build = Json::object(vec![("mode", Json::string("build"))]);
    let built = call_json(port, "POST", &path, Some(&build));
    assert_eq!(built.get("mode").and_then(Json::as_str), Some("build"));
}

fn prove_resume_cancel(port: u16, session_id: &str, run_id: &str, engine: &str, auth: &str) {
    let resume_path = format!("/v1/coding/sessions/{session_id}/resume");
    let resumed = call_json(port, "POST", &resume_path, None);
    assert_eq!(
        resumed.get("loaded").and_then(Json::as_bool),
        Some(true),
        "resume: {resumed}"
    );
    assert_eq!(resumed.get("run_count").and_then(Json::as_u32), Some(1));
    let cancelled = prove_cancel(port, session_id);
    let session_view = get_json(port, &format!("/v1/coding/sessions/{session_id}"));
    println!(
        "REAL_CODING_PROOF engine={engine} auth={auth} session={session_id} run={run_id} state=completed file=present changes=present mode_switch=true restart_resume=true cancel={cancelled} title={:?}",
        session_view.get("title").and_then(Json::as_str)
    );
}

fn prove_cancel(port: u16, session_id: &str) -> bool {
    let prompt = "Count from 1 to 500, one number per line, in one message. Do not use tools and do not modify files.";
    let body = Json::object(vec![("prompt", Json::string(prompt))]);
    let path = format!("/v1/coding/sessions/{session_id}/messages");
    let (status, text) = request(port, "POST", &path, Some(&body));
    assert_eq!(status, 202, "send cancel prompt: {text}");
    let run = json::parse(&text).expect("run");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("cancel run id")
        .to_string();
    std::thread::sleep(Duration::from_millis(700));
    let cancel_path = format!("/v1/coding/sessions/{session_id}/cancel");
    let (status, text) = request(port, "POST", &cancel_path, Some(&Json::object(vec![])));
    assert_eq!(status, 202, "cancel: {text}");
    let cancel = json::parse(&text).expect("cancel response");
    assert_eq!(
        cancel.get("cancelled").and_then(Json::as_bool),
        Some(true),
        "cancel response: {cancel}"
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let detail = get_json(port, &format!("/v1/runs/{run_id}/detail"));
        let terminal = detail
            .get("run")
            .and_then(|run| run.get("terminal"))
            .and_then(Json::as_bool)
            .unwrap_or(false);
        if terminal {
            assert_eq!(run_state(&detail), "cancelled", "cancel detail: {detail}");
            return true;
        }
        assert!(Instant::now() < deadline, "cancel timed out: {detail}");
        std::thread::sleep(Duration::from_millis(150));
    }
}
