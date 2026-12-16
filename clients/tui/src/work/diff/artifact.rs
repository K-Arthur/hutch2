use serde_json::Value;

use crate::model::RunDetail;
use crate::work::diff::{ChangeEntry, DiffLine, DiffView};
use crate::work::receipts::TraceRef;

pub(super) struct ArtifactView {
    pub id: String,
    pub state: String,
    pub entries: Vec<ChangeEntry>,
}

pub(super) fn artifact_from_detail(detail: &RunDetail) -> Option<ArtifactView> {
    let (artifact, seq) = latest_artifact(detail)?;
    let id = artifact
        .get("artifact_id")
        .and_then(Value::as_str)
        .unwrap_or("diff")
        .to_string();
    let state = artifact
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("recorded")
        .to_string();
    let files = artifact
        .get("files")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let entries = files
        .iter()
        .map(|file| file_entry(file, &state, seq))
        .collect();
    Some(ArtifactView { id, state, entries })
}

pub(super) fn finish_view(run_id: &str, view: ArtifactView, note: String) -> DiffView {
    let entries = view.entries.len();
    let summary = format!(
        "S1.11 diff artifact {} · state {} · {} file(s)",
        view.id, view.state, entries
    );
    let _ = note;
    DiffView {
        run_id: run_id.to_string(),
        entries: view.entries,
        artifact_available: true,
        artifact_id: Some(view.id),
        artifact_state: Some(view.state),
        note: summary,
    }
}

fn latest_artifact(detail: &RunDetail) -> Option<(Value, Option<u64>)> {
    let mut artifact: Option<Value> = None;
    let mut seq = None;
    for record in &detail.unmapped {
        if record.get("source").and_then(Value::as_str) != Some("hutch:coding") {
            continue;
        }
        let Some(raw) = record.get("raw") else {
            continue;
        };
        match raw.get("artifact_kind").and_then(Value::as_str) {
            Some("coding_diff") => {
                artifact = Some(raw.clone());
                seq = record
                    .get("store_seq")
                    .or_else(|| record.get("seq"))
                    .and_then(Value::as_u64);
            }
            Some("coding_diff_resolution") => apply_resolution(&mut artifact, raw),
            Some("coding_diff_discarded") => apply_discard(&mut artifact, raw),
            _ => {}
        }
    }
    artifact.map(|value| (value, seq))
}

fn apply_resolution(artifact: &mut Option<Value>, raw: &Value) {
    let Some(current) = artifact.as_mut() else {
        return;
    };
    if current.get("artifact_id") != raw.get("artifact_id") {
        return;
    }
    if let Some(state) = raw.get("state") {
        set_field(current, "state", state.clone());
    }
    if let Some(files) = raw.get("files") {
        set_field(current, "files", files.clone());
    }
}

fn apply_discard(artifact: &mut Option<Value>, raw: &Value) {
    let Some(current) = artifact.as_mut() else {
        return;
    };
    if current.get("artifact_id") == raw.get("artifact_id") {
        set_field(current, "state", Value::String("discarded".to_string()));
    }
}

fn set_field(target: &mut Value, key: &str, value: Value) {
    if let Some(object) = target.as_object_mut() {
        object.insert(key.to_string(), value);
    }
}

fn file_entry(file: &Value, artifact_state: &str, seq: Option<u64>) -> ChangeEntry {
    let path = file
        .get("display_path")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .or_else(|| file.get("path").and_then(Value::as_str))
        .unwrap_or("file")
        .to_string();
    let (lines, added_lines, removed_lines) = parse_hunks(file);
    let additions = file
        .get("added")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .or(added_lines);
    let deletions = file
        .get("removed")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .or(removed_lines);
    let applied = file
        .get("applied")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let state = if applied {
        "applied".to_string()
    } else {
        artifact_state.to_string()
    };
    let approval = file
        .pointer("/policy/approval_id")
        .and_then(Value::as_str)
        .map(|id| format!("approval {id}"))
        .or_else(|| {
            file.pointer("/policy/decision")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "artifact".to_string());
    ChangeEntry {
        path,
        tool: "coding_diff".to_string(),
        tool_call_id: String::new(),
        state,
        approval,
        additions,
        deletions,
        lines,
        trace: seq.map(|store_seq| TraceRef {
            kind: "hutch:coding artifact".to_string(),
            run_seq: None,
            store_seq: Some(store_seq),
            source: "hutch:coding".to_string(),
        }),
    }
}

fn parse_hunks(file: &Value) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    let mut lines = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;
    let Some(hunks) = file.get("hunks").and_then(Value::as_array) else {
        return (lines, None, None);
    };
    for hunk in hunks {
        let header = format!(
            "@@ -{},{} +{},{} @@",
            hunk.get("old_start").and_then(Value::as_u64).unwrap_or(0),
            hunk.get("old_len").and_then(Value::as_u64).unwrap_or(0),
            hunk.get("new_start").and_then(Value::as_u64).unwrap_or(0),
            hunk.get("new_len").and_then(Value::as_u64).unwrap_or(0)
        );
        lines.push(DiffLine::Note(header));
        for line in hunk
            .get("lines")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let text = line
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            match line.get("op").and_then(Value::as_str) {
                Some("add") => {
                    added += 1;
                    lines.push(DiffLine::Add(text));
                }
                Some("remove") => {
                    removed += 1;
                    lines.push(DiffLine::Del(text));
                }
                _ => lines.push(DiffLine::Context(text)),
            }
        }
    }
    (lines, Some(added), Some(removed))
}
