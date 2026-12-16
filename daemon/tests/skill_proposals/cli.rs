use std::process::Command;

use hutch_daemon::json::{self, Json};
use hutch_daemon::store::{RunStart, Store, TerminalRun, TerminalState};
use hutch_daemon::supervisor::paths;
use hutch_daemon::time::now_rfc3339;

use crate::support::{self, TestDir};

const RUN_ID: &str = "run-cli-memory-proposal";

fn seed_completed_run(app_data: &std::path::Path) {
    let store = Store::open(paths::transcript_path(app_data)).expect("store");
    let now = now_rfc3339();
    store
        .start_run(RunStart {
            run_id: RUN_ID.to_string(),
            session_id: Some("sess-cli".to_string()),
            prompt: "remember the CLI fact".to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: now.clone(),
        })
        .expect("run start");
    store
        .end_run(&TerminalRun {
            run_id: RUN_ID.to_string(),
            state: TerminalState::Completed,
            detail: "done".to_string(),
            ended_at: now,
        })
        .expect("run end");
}

fn cli(app_data: &std::path::Path, args: &[&str]) -> Json {
    let output = Command::new(env!("CARGO_BIN_EXE_hutch-daemon"))
        .args(args)
        .args(["--app-data", &app_data.to_string_lossy()])
        .output()
        .expect("run hutch-daemon");
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    json::parse(String::from_utf8_lossy(&output.stdout).trim()).expect("json output")
}

#[test]
fn cli_memory_write_parks_and_applies_only_after_cli_approval() {
    let dir = TestDir::new("proposal-cli-memory");
    let app_data = dir.app_data();
    support::write_policy(&app_data, &app_data.join("workspace"), 60);
    seed_completed_run(&app_data);
    let view = cli(
        &app_data,
        &[
            "memory",
            "write",
            "--run-id",
            RUN_ID,
            "--text",
            "CLI-FACT\n",
        ],
    );
    assert_eq!(view.get("state").and_then(Json::as_str), Some("pending"));
    let approval_id = view
        .get("approval_id")
        .and_then(Json::as_str)
        .expect("approval id");
    let target = app_data.join("memory/bots/default.md");
    assert!(!target.exists(), "CLI memory write wrote before approval");
    cli(
        &app_data,
        &[
            "policy",
            "decide",
            "--approval-id",
            approval_id,
            "--decision",
            "approve_once",
        ],
    );
    assert_eq!(
        std::fs::read_to_string(&target).expect("memory written"),
        "CLI-FACT\n"
    );
    let store = Store::open(paths::transcript_path(&app_data)).expect("store");
    assert!(store.records().expect("records").iter().any(|record| {
        record.get("source").and_then(Json::as_str) == Some("hutch:proposals")
            && record
                .get("raw")
                .and_then(|raw| raw.get("event"))
                .and_then(Json::as_str)
                == Some("disposed")
    }));
}
