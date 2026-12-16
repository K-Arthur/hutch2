mod support;

use hutch_tui::app::{Focus, Screen};
use hutch_tui::model::{RunDetail, RunSummary};
use hutch_tui::ui;
use hutch_tui::work::diff::build_diff;
use serde_json::{Value, json};
use support::*;

fn artifact() -> Value {
    json!({
        "artifact_kind": "coding_diff",
        "artifact_id": "diff-run-artifact-1",
        "run_id": "run-artifact-1",
        "state": "pending_approval",
        "summary": "one-line calculator fix",
        "files": [{
            "path": "/workspace/calculator.py",
            "display_path": "calculator.py",
            "change": "modified",
            "inside_workspace": true,
            "source": "session",
            "added": 1,
            "removed": 1,
            "hunks": [{
                "old_start": 1,
                "old_len": 2,
                "new_start": 1,
                "new_len": 2,
                "lines": [
                    {"op": "context", "text": "def add(a, b):"},
                    {"op": "remove", "text": "    return a - b"},
                    {"op": "add", "text": "    return a + b"}
                ]
            }],
            "policy": null,
            "applied": false,
            "error": null,
            "command": null
        }],
        "patch": "--- a/calculator.py\n+++ b/calculator.py\n@@ -1,2 +1,2 @@\n def add(a, b):\n-    return a - b\n+    return a + b\n"
    })
}

fn artifact_detail() -> RunDetail {
    RunDetail {
        run: RunSummary {
            id: "run-artifact-1".into(),
            bot_id: "default".into(),
            state: "completed".into(),
            terminal: true,
            prompt: "Fix calculator".into(),
            ..RunSummary::default()
        },
        events: vec![],
        unmapped: vec![json!({
            "store_seq": 7,
            "run_seq": 5,
            "record_kind": "unmapped",
            "source": "hutch:coding",
            "reason": "coding diff artifact: diff-run-artifact-1",
            "raw": artifact()
        })],
        tool_calls: vec![],
        next_cursor: None,
        run_cap_usd: None,
    }
}

#[test]
fn diff_view_reads_the_real_s1_11_artifact_hunks() {
    let detail = artifact_detail();
    let view = build_diff(&detail, &[]);
    assert!(view.artifact_available);
    assert_eq!(view.artifact_id.as_deref(), Some("diff-run-artifact-1"));
    assert_eq!(view.artifact_state.as_deref(), Some("pending_approval"));
    assert!(
        view.note
            .starts_with("S1.11 diff artifact diff-run-artifact-1"),
        "{}",
        view.note
    );
    assert_eq!(view.entries.len(), 1);
    let entry = &view.entries[0];
    assert_eq!(entry.path, "calculator.py");
    assert_eq!(entry.additions, Some(1));
    assert_eq!(entry.deletions, Some(1));
    assert_eq!(entry.state, "pending_approval");
    assert!(
        entry
            .lines
            .iter()
            .any(|line| matches!(line, hutch_tui::work::diff::DiffLine::Add(text) if text.contains("return a + b")))
    );
    assert!(
        entry
            .lines
            .iter()
            .any(|line| matches!(line, hutch_tui::work::diff::DiffLine::Del(text) if text.contains("return a - b")))
    );
    assert!(entry.lines.iter().any(|line| {
        matches!(line, hutch_tui::work::diff::DiffLine::Note(text) if text.starts_with("@@ -1,2 +1,2 @@"))
    }));
}

#[test]
fn coding_screen_renders_artifact_hunks_and_names_absence_when_missing() {
    let mut app = base_app();
    app.screen = Screen::Coding;
    app.focus = Focus::Stream;
    app.work.diff_run = Some("run-artifact-1".into());
    app.work
        .details
        .insert("run-artifact-1".into(), artifact_detail());
    let wide = text(&ui::render(&app, 120, 40));
    for needle in [
        "Diff · S1.11 artifact",
        "S1.11 diff artifact diff-run-artifact-1 · state pending_approval",
        "calculator.py",
        "+1 -1",
        "@@ -1,2 +1,2 @@",
        "+     return a + b",
        "-     return a - b",
    ] {
        assert!(wide.contains(needle), "missing {needle:?}\n{wide}");
    }
    assert!(!wide.contains("No diff artifact recorded"), "{wide}");
    let compact_buffer = ui::render(&app, 80, 24);
    let compact = text(&compact_buffer);
    assert!(compact.contains("Diff · S1.11 artifact"), "{compact}");
    assert!(compact.contains("calculator.py"), "{compact}");
    for line in compact_buffer.lines() {
        assert_eq!(line.chars().count(), 80);
    }

    let mut missing = base_app();
    missing.screen = Screen::Coding;
    missing.work.diff_run = Some("run-plain".into());
    missing.work.details.insert(
        "run-plain".into(),
        RunDetail {
            run: RunSummary {
                id: "run-plain".into(),
                state: "completed".into(),
                terminal: true,
                ..RunSummary::default()
            },
            ..Default::default()
        },
    );
    let plain = text(&ui::render(&missing, 120, 40));
    assert!(
        plain.contains("Diff · record-derived (no S1.11 artifact)"),
        "{plain}"
    );
    assert!(plain.contains("No diff artifact recorded"), "{plain}");
}

#[test]
fn artifact_resolution_replaces_the_files_shown() {
    let mut detail = artifact_detail();
    detail.unmapped.push(json!({
        "store_seq": 9,
        "record_kind": "unmapped",
        "source": "hutch:coding",
        "reason": "coding diff resolution: diff-run-artifact-1",
        "raw": {
            "artifact_kind": "coding_diff_resolution",
            "artifact_id": "diff-run-artifact-1",
            "state": "applied",
            "files": [{
                "path": "/workspace/calculator.py",
                "display_path": "calculator.py",
                "added": 2,
                "removed": 0,
                "hunks": [{
                    "old_start": 1, "old_len": 1, "new_start": 1, "new_len": 2,
                    "lines": [
                        {"op": "context", "text": "def add(a, b):"},
                        {"op": "add", "text": "    # fixed"},
                        {"op": "add", "text": "    return a + b"}
                    ]
                }],
                "applied": true
            }]
        }
    }));
    let view = build_diff(&detail, &[]);
    assert_eq!(view.artifact_state.as_deref(), Some("applied"));
    assert_eq!(view.entries[0].state, "applied");
    assert_eq!(view.entries[0].additions, Some(2));
    assert_eq!(view.entries[0].deletions, Some(0));
}
