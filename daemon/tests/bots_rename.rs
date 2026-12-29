#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use std::path::Path;
use std::process::Command;

use hutch_daemon::json::{self, Json};

use harness::{Harness, call, get, wait_for_state};

fn full_body(name: &str) -> String {
    Json::object(vec![
        ("id", Json::string("default")),
        ("name", Json::string(name)),
        ("face", Json::string("hutch-resident-1")),
        ("job_description", Json::string("Hutch's main assistant")),
        ("persona", Json::string("MAIN-PERSONA")),
        (
            "tools",
            Json::Array(vec![Json::string("shell"), Json::string("read_file")]),
        ),
        ("workspace", Json::string("workspace")),
        (
            "schedule",
            Json::object(vec![("kind", Json::string("manual"))]),
        ),
        (
            "memory",
            Json::object(vec![("shared_with", Json::Array(vec![]))]),
        ),
    ])
    .to_string()
}

fn create_main_bot(port: u16) {
    let (status, body) = call(
        port,
        "POST",
        "/v1/bots",
        Some("idem-bot-create-1"),
        &full_body("Hutch"),
    );
    assert_eq!(status, 201, "{body}");
    let created = json::parse(&body).expect("created bot");
    assert_eq!(created.get("name").and_then(Json::as_str), Some("Hutch"));
}

fn create_default_run(port: u16) -> String {
    let (status, body) = call(
        port,
        "POST",
        "/v1/runs",
        Some("idem-rename-run-1"),
        r#"{"prompt":"hello","bot_id":"default"}"#,
    );
    assert_eq!(status, 201, "{body}");
    let run_id = json::parse(&body)
        .expect("run")
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    wait_for_state(port, &run_id, "completed");
    run_id
}

fn rename_to_miles(port: u16) {
    let (status, body) = call(
        port,
        "PATCH",
        "/v1/bots/default",
        Some("idem-bot-rename-1"),
        r#"{"name":"Miles"}"#,
    );
    assert_eq!(status, 200, "{body}");
    let renamed = json::parse(&body).expect("renamed bot");
    assert_eq!(renamed.get("name").and_then(Json::as_str), Some("Miles"));
    assert_eq!(
        renamed.get("configured").and_then(Json::as_bool),
        Some(true)
    );
}

fn assert_bot_surfaces_show_miles(port: u16) {
    let shown = get(port, "/v1/bots/default");
    assert_eq!(shown.get("name").and_then(Json::as_str), Some("Miles"));
    let listed = get(port, "/v1/bots");
    let default = listed
        .as_array()
        .expect("bot list")
        .iter()
        .find(|bot| bot.get("id").and_then(Json::as_str) == Some("default"))
        .expect("default bot listed");
    assert_eq!(default.get("name").and_then(Json::as_str), Some("Miles"));
}

fn assert_cli_shows_miles(app_data: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_hutch-daemon"))
        .args([
            "bot",
            "show",
            "--id",
            "default",
            "--app-data",
            app_data.to_str().expect("path"),
        ])
        .output()
        .expect("run cli");
    assert!(
        output.status.success(),
        "cli failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cli_view = json::parse(String::from_utf8_lossy(&output.stdout).trim()).expect("cli json");
    assert_eq!(cli_view.get("name").and_then(Json::as_str), Some("Miles"));
}

fn assert_invalid_bot_rejected(port: u16) {
    let (status, problem) = call(
        port,
        "POST",
        "/v1/bots",
        Some("idem-bot-bad-1"),
        r#"{"id":"broken","name":"Broken","unknown":true}"#,
    );
    assert_eq!(status, 400);
    let problem = json::parse(&problem).expect("problem");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("invalid_bot")
    );
}

#[test]
fn renaming_the_main_assistant_is_configuration_only() {
    let raw = Json::object(vec![
        ("tool", Json::string("shell")),
        ("command", Json::string("echo hi")),
    ]);
    let harness = Harness::new("s19-rename", "shell", &raw, "command: echo hi", 60);
    let app_data = harness.app_data();
    std::fs::create_dir_all(app_data.join("workspace")).expect("main agent workspace");
    create_main_bot(harness.port);

    let memory_dir = app_data.join("memory/bots");
    std::fs::create_dir_all(&memory_dir).expect("memory dir");
    let about_you = app_data.join("memory/about-you.md");
    let main_memory = memory_dir.join("default.md");
    std::fs::write(&about_you, "SHARED-MEMORY-BYTES\n").expect("about you");
    std::fs::write(&main_memory, "MAIN-MEMORY-BYTES\n").expect("main memory");
    let run_id = create_default_run(harness.port);
    let transcript = app_data.join("transcript/events.jsonl");
    let transcript_before = std::fs::read(&transcript).expect("transcript bytes");
    let about_before = std::fs::read(&about_you).expect("about bytes");
    let main_before = std::fs::read(&main_memory).expect("memory bytes");

    rename_to_miles(harness.port);
    assert_bot_surfaces_show_miles(harness.port);
    assert_eq!(
        std::fs::read(&transcript).expect("transcript bytes"),
        transcript_before,
        "rename rewrote run history"
    );
    assert_eq!(std::fs::read(&about_you).expect("about"), about_before);
    assert_eq!(std::fs::read(&main_memory).expect("memory"), main_before);
    let detail = harness
        .open_store()
        .run(&run_id)
        .expect("run")
        .expect("run");
    assert_eq!(detail.run.bot_id, "default");
    assert_cli_shows_miles(app_data);
    assert_invalid_bot_rejected(harness.port);
}
