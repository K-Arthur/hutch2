use hutch_daemon::json::Json;

use crate::checks::{
    assert_lossless, assert_permission_config, binding, event_of, events, find_artifact, parse_log,
    run_id, unmapped, wait_process_gone,
};
use crate::support::{BOT, CALCULATOR_FIXED, Harness};

const FAKE_EDIT: &str = include_str!("fake_edit.py");

#[test]
fn edit_lands_as_diff_artifact_and_discard_restores_workspace() {
    let harness = Harness::new("coding-edit", FAKE_EDIT);
    let before = std::fs::read(harness.workspace.join("calculator.py")).expect("before");
    let tests_before =
        std::fs::read(harness.workspace.join("test_calculator.py")).expect("tests before");
    let run = harness.start_coding("Fix the planted bug in calculator.py.", "idem-edit-run-1");
    let id = run_id(&run);
    assert_eq!(run.get("backend").and_then(Json::as_str), Some("opencode"));
    assert_eq!(run.get("bot_id").and_then(Json::as_str), Some(BOT));
    let detail = harness.wait_terminal(&id);
    assert_eq!(crate::support::run_state(&detail), "completed");
    assert_workspace_after_edit(&harness, &tests_before);
    assert_transcript_edit(&detail);
    assert_lossless(&harness, &detail, &id);
    let records = harness.store().records().expect("records");
    assert_attached_artifact(&records, &id);
    assert_binding_and_log(&harness, &records, &id);
    assert_diff_and_discard(&harness, &id, &before);
}

fn assert_workspace_after_edit(harness: &Harness, tests_before: &[u8]) {
    assert_eq!(
        std::fs::read(harness.workspace.join("calculator.py")).expect("after"),
        CALCULATOR_FIXED.as_bytes()
    );
    assert_eq!(
        std::fs::read(harness.workspace.join("test_calculator.py")).expect("tests after"),
        tests_before
    );
}

fn assert_transcript_edit(detail: &Json) {
    let events = events(detail);
    let started = event_of(&events, "run.started").expect("run.started");
    assert_eq!(
        started
            .get("source")
            .and_then(|source| source.get("kind"))
            .and_then(Json::as_str),
        Some("acp")
    );
    let proposed = event_of(&events, "tool.proposed").expect("tool.proposed");
    let payload = proposed.get("payload").expect("payload");
    assert_eq!(
        payload.get("args_source").and_then(Json::as_str),
        Some("tool_call+tool_call_update")
    );
    assert_eq!(
        payload
            .get("raw_input")
            .and_then(|input| input.get("path"))
            .and_then(Json::as_str),
        Some("calculator.py")
    );
    assert_eq!(
        payload
            .get("raw_input")
            .and_then(|input| input.get("newString"))
            .and_then(Json::as_str),
        Some("    return a + b")
    );
    assert!(event_of(&events, "tool.executed").is_some());
    assert_run_ended(&events);
    let unmapped = unmapped(detail);
    assert!(unmapped.iter().any(|record| {
        record
            .get("reason")
            .and_then(Json::as_str)
            .is_some_and(|reason| reason.contains("usage_update context meter"))
    }));
    assert!(unmapped.iter().any(|record| {
        record
            .get("reason")
            .and_then(Json::as_str)
            .is_some_and(|reason| reason.contains("protocol handshake"))
    }));
}

fn assert_run_ended(events: &[Json]) {
    let ended = event_of(events, "run.ended").expect("run.ended");
    let payload = ended.get("payload").expect("run ended payload");
    assert_eq!(
        payload.get("content").and_then(Json::as_str),
        Some("Fixed the bug.")
    );
    assert_eq!(payload.get("chunk_count").and_then(Json::as_u32), Some(2));
    assert_eq!(
        payload.get("content_matches").and_then(Json::as_bool),
        Some(true)
    );
}

fn assert_attached_artifact(records: &[Json], id: &str) {
    let attached = find_artifact(records, id).expect("attached artifact");
    let raw = attached.get("raw").expect("artifact raw");
    assert_eq!(
        raw.get("summary").and_then(Json::as_str),
        Some("Fixed the bug.")
    );
    let files = raw
        .get("files")
        .and_then(Json::as_array)
        .expect("artifact files");
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].get("change").and_then(Json::as_str),
        Some("modified")
    );
    assert!(
        files[0]
            .get("hunks")
            .and_then(Json::as_array)
            .is_some_and(|hunks| !hunks.is_empty())
    );
    assert_eq!(
        files[0]
            .get("policy")
            .and_then(|policy| policy.get("reason_code"))
            .and_then(Json::as_str),
        Some("allowed_by_allowlist")
    );
}

fn assert_binding_and_log(harness: &Harness, records: &[Json], id: &str) {
    let binding_record = binding(records, id).expect("binding");
    let binding_raw = binding_record.get("raw").expect("binding raw");
    assert_eq!(
        binding_raw.get("chat_id").and_then(Json::as_str),
        Some("chat-1")
    );
    let (config_path, pid) = assert_permission_config(binding_raw);
    let log = parse_log(&harness.root().join("fake.log"));
    assert!(log.contains("permission allow-once"), "{log}");
    assert!(log.contains("session/close"), "{log}");
    assert!(log.contains("session/new cwd="), "{log}");
    wait_process_gone(pid);
    let run_dir = harness.app_data.join("coding/runs").join(id);
    assert!(run_dir.join("diff.json").exists());
    assert!(run_dir.join("diff.patch").exists());
    assert!(config_path.ends_with("opencode/opencode.json"));
}

fn assert_diff_and_discard(harness: &Harness, id: &str, before: &[u8]) {
    let projected = harness.diff(id);
    assert_eq!(
        projected.get("state").and_then(Json::as_str),
        Some("applied")
    );
    assert_eq!(
        projected
            .get("files")
            .and_then(Json::as_array)
            .and_then(|files| files[0].get("applied"))
            .and_then(Json::as_bool),
        Some(true)
    );
    let discarded = harness.discard(id);
    assert_eq!(
        discarded.get("state").and_then(Json::as_str),
        Some("discarded")
    );
    assert_eq!(
        std::fs::read(harness.workspace.join("calculator.py")).expect("discarded bytes"),
        before,
        "discard did not restore the workspace bytes"
    );
}
