//! Workspace and session Git diff views plus policy-gated commit runs.

use std::collections::HashMap;
use std::path::Path;

use crate::json::Json;

use super::CodingWorkspace;
use super::error::CodingError;
use super::git;

pub(crate) fn workspace_changes(
    service: &CodingWorkspace,
    workspace_id: &str,
) -> Result<Json, CodingError> {
    let record = service
        .workspaces
        .get(workspace_id)
        .ok_or_else(|| CodingError::new("workspace_not_found", "coding workspace not found"))?;
    let workspace = std::path::PathBuf::from(&record.path);
    let summary = git::inspect(&workspace);
    let mut value = git::diff_payload(&workspace, &summary);
    if let Json::Object(entries) = &mut value {
        entries.push(("workspace_id".to_string(), Json::string(workspace_id)));
        entries.push(("workspace".to_string(), Json::string(&record.path)));
        entries.push(("trusted".to_string(), Json::from(record.trusted)));
    }
    Ok(value)
}

pub(crate) fn session_changes(
    service: &CodingWorkspace,
    session_id: &str,
) -> Result<Json, CodingError> {
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
    let workspace = std::path::PathBuf::from(&record.workspace);
    let summary = git::inspect(&workspace);
    let baseline = latest_snapshot(service, session_id);
    let mut value = git::diff_payload(&workspace, &summary);
    apply_conflict_guard(&workspace, &baseline, &mut value);
    if let Json::Object(entries) = &mut value {
        entries.push(("session_id".to_string(), Json::string(session_id)));
        entries.push((
            "workspace_id".to_string(),
            Json::string(&record.workspace_id),
        ));
        entries.push(("workspace".to_string(), Json::string(&record.workspace)));
        entries.push(("trusted".to_string(), Json::from(record.trusted)));
    }
    Ok(value)
}

fn latest_snapshot(service: &CodingWorkspace, session_id: &str) -> HashMap<String, String> {
    let Ok(runs) = service.store.runs() else {
        return HashMap::new();
    };
    let Ok(records) = service.store.records() else {
        return HashMap::new();
    };
    let run_ids: Vec<String> = runs
        .into_iter()
        .filter(|run| run.session_id.as_deref() == Some(session_id))
        .map(|run| run.run_id)
        .collect();
    for run_id in run_ids {
        let mut found = None;
        for record in records.iter().rev() {
            if record.get("run_id").and_then(Json::as_str) != Some(run_id.as_str()) {
                continue;
            }
            let Some(raw) = record.get("raw") else {
                continue;
            };
            if raw.get("artifact_kind").and_then(Json::as_str) == Some("coding_turn_snapshot") {
                found = Some(parse_snapshot(raw));
                break;
            }
        }
        if let Some(snapshot) = found {
            return snapshot;
        }
    }
    HashMap::new()
}

fn parse_snapshot(raw: &Json) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some(files) = raw.get("files").and_then(Json::as_array) {
        for file in files {
            if let (Some(path), Some(digest)) = (
                file.get("path").and_then(Json::as_str),
                file.get("sha256").and_then(Json::as_str),
            ) {
                map.insert(path.to_string(), digest.to_string());
            }
        }
    }
    map
}

fn apply_conflict_guard(workspace: &Path, baseline: &HashMap<String, String>, value: &mut Json) {
    let mut outside_edits = false;
    let Json::Object(entries) = value else {
        return;
    };
    let Some((_, Json::Array(files))) = entries.iter_mut().find(|(key, _)| key == "files") else {
        return;
    };
    for file in files.iter_mut() {
        let Some(path) = file.get("path").and_then(Json::as_str).map(str::to_string) else {
            continue;
        };
        let Some(expected) = baseline.get(&path) else {
            continue;
        };
        let current = std::fs::read(workspace.join(&path))
            .ok()
            .map(|bytes| crate::sha256::sha256_hex(&bytes));
        let changed = current.as_deref() != Some(expected.as_str());
        if changed {
            outside_edits = true;
        }
        if let Json::Object(fields) = file
            && let Some(entry) = fields.iter_mut().find(|(key, _)| key == "outside_change")
        {
            entry.1 = Json::from(changed);
        } else if let Json::Object(fields) = file {
            fields.push(("outside_change".to_string(), Json::from(changed)));
        }
    }
    if let Some((_, entry)) = entries.iter_mut().find(|(key, _)| key == "outside_edits") {
        *entry = Json::from(outside_edits);
    }
}
