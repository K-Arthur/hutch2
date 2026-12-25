#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use hutch_daemon::json::{self, Json};
use hutch_daemon::skills;

fn write_skill(app_data: &std::path::Path) {
    let root = app_data.join("skills").join("notes");
    std::fs::create_dir_all(root.join("scripts")).expect("skill dirs");
    let skill_md = "---\nname: Notes Helper\ndescription: Composes a note summary.\nallowed-tools: write_file, shell\n---\n\nUse the compose script to turn input.txt into summary.txt. Marker: FULL-INSTRUCTION-MARKER-7.\n";
    std::fs::write(root.join("SKILL.md"), skill_md).expect("SKILL.md");
    let script = "#!/usr/bin/env python3\nimport pathlib\ntext = pathlib.Path('input.txt').read_text().strip()\npathlib.Path('summary.txt').write_text('SUMMARY:' + text.upper() + '\\n')\nprint('composed:' + text.upper())\n# SCRIPT-MARKER-9\n";
    std::fs::write(root.join("scripts/compose.py"), script).expect("script");
}

fn get_json(port: u16, path: &str) -> Json {
    let (status, body) = harness::call(port, "GET", path, None, "");
    assert_eq!(status, 200, "{path}: {body}");
    json::parse(&body).expect("json")
}

fn assert_full_view_and_return_digest(port: u16) -> String {
    let list = get_json(port, "/v1/skills");
    let items = list.as_array().expect("skills array");
    assert!(
        items.len() > 1,
        "built-in and installed skills are discovered"
    );
    let summary = items
        .iter()
        .find(|item| item.get("id").and_then(Json::as_str) == Some("notes"))
        .expect("notes skill summary");
    assert_eq!(summary.get("id").and_then(Json::as_str), Some("notes"));
    assert_eq!(
        summary
            .get("gate")
            .and_then(|gate| gate.get("passed"))
            .and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        summary.get("web_search").and_then(Json::as_bool),
        Some(false)
    );
    let digest = summary
        .get("digest")
        .and_then(Json::as_str)
        .expect("digest")
        .to_string();
    assert_full_contents(port);
    digest
}

fn assert_full_contents(port: u16) {
    let full = get_json(port, "/v1/skills/notes");
    let instructions = full
        .get("instructions")
        .and_then(Json::as_str)
        .expect("instructions");
    assert!(instructions.contains("FULL-INSTRUCTION-MARKER-7"));
    let contents = full
        .get("contents")
        .and_then(Json::as_array)
        .expect("contents");
    let content = |path: &str| {
        contents
            .iter()
            .find(|file| file.get("path").and_then(Json::as_str) == Some(path))
            .and_then(|file| file.get("content"))
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string()
    };
    assert!(content("scripts/compose.py").contains("SCRIPT-MARKER-9"));
    assert!(content("SKILL.md").contains("FULL-INSTRUCTION-MARKER-7"));
}

fn pass_gate_over_http(port: u16, digest: &str) {
    let (status, _) = harness::call(
        port,
        "POST",
        "/v1/skills/notes/gate",
        None,
        r#"{"digest":"wrong-digest"}"#,
    );
    assert_eq!(status, 409);
    let body = format!(r#"{{"digest":"{digest}"}}"#);
    let (status, response) = harness::call(port, "POST", "/v1/skills/notes/gate", None, &body);
    assert_eq!(status, 200, "{response}");
    let gate = json::parse(&response).expect("gate json");
    assert_eq!(
        gate.get("gate")
            .and_then(|value| value.get("passed"))
            .and_then(Json::as_bool),
        Some(true)
    );
}

fn assert_recorded_and_rearmed(
    port: u16,
    app_data: &std::path::Path,
    store: &hutch_daemon::store::Store,
    digest: &str,
) {
    let records = store.records().expect("records");
    let recorded = records
        .iter()
        .find(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some("hutch:skills")
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("event"))
                    .and_then(Json::as_str)
                    == Some("gate_passed")
        })
        .expect("gate record in store");
    assert_eq!(
        recorded.get("session_id").and_then(Json::as_str),
        Some("skill-gate:notes")
    );
    assert_eq!(
        recorded
            .get("raw")
            .and_then(|raw| raw.get("digest"))
            .and_then(Json::as_str),
        Some(digest)
    );
    let reloaded = skills::load_skill(app_data, "notes").expect("reload");
    assert!(
        skills::gate::gate_status(store, &reloaded)
            .expect("status")
            .passed
    );
    let script_path = app_data.join("skills/notes/scripts/compose.py");
    let mut script = std::fs::read_to_string(&script_path).expect("read script");
    script.push_str("# CHANGED-AFTER-GATE\n");
    std::fs::write(&script_path, script).expect("rewrite script");
    let changed = skills::load_skill(app_data, "notes").expect("reload changed");
    assert_ne!(changed.digest, digest);
    let status = skills::gate::gate_status(store, &changed).expect("status changed");
    assert!(
        !status.passed,
        "replacing a skill file must re-arm the gate"
    );
    assert_eq!(status.accepted_digest.as_deref(), Some(digest));
    let after = get_json(port, "/v1/skills/notes");
    assert_eq!(
        after
            .get("gate")
            .and_then(|gate| gate.get("passed"))
            .and_then(Json::as_bool),
        Some(false)
    );
}

#[test]
fn skill_contents_are_viewable_in_the_channel_and_gate_is_recorded_and_rearmed() {
    let h = harness::Harness::new(
        "s110-skill-view",
        "shell",
        &Json::object(vec![]),
        "echo hi",
        60,
    );
    let app_data = h.app_data().to_path_buf();
    write_skill(&app_data);
    let digest = assert_full_view_and_return_digest(h.port);
    pass_gate_over_http(h.port, &digest);
    let store = h.open_store();
    assert_recorded_and_rearmed(h.port, &app_data, &store, &digest);
}
