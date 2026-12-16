use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::sha256;
use crate::supervisor::coding::CodingError;
use crate::supervisor::coding::permission::{OutsideKind, OutsideProposal};

use super::hunks::{self, Hunk};
use super::snapshot::{self, Snapshot};

#[derive(Clone, Debug)]
pub struct PolicyOutcome {
    pub decision: String,
    pub reason_code: String,
    pub explanation: String,
    pub decision_id: String,
    pub approval_id: Option<String>,
    pub final_state: String,
}

impl PolicyOutcome {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("decision", Json::string(&self.decision)),
            ("reason_code", Json::string(&self.reason_code)),
            ("explanation", Json::string(&self.explanation)),
            ("decision_id", Json::string(&self.decision_id)),
            ("approval_id", Json::from(self.approval_id.clone())),
            ("final_state", Json::string(&self.final_state)),
        ])
    }

    pub fn from_json(value: &Json) -> Self {
        Self {
            decision: string_or(value, "decision", ""),
            reason_code: string_or(value, "reason_code", ""),
            explanation: string_or(value, "explanation", ""),
            decision_id: string_or(value, "decision_id", ""),
            approval_id: value
                .get("approval_id")
                .and_then(Json::as_str)
                .map(str::to_string),
            final_state: string_or(value, "final_state", ""),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FileChange {
    pub path: String,
    pub display_path: String,
    pub change: String,
    pub inside_workspace: bool,
    pub source: String,
    pub old_sha256: Option<String>,
    pub new_sha256: Option<String>,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<Hunk>,
    pub policy: Option<PolicyOutcome>,
    pub applied: bool,
    pub error: Option<String>,
    pub command: Option<String>,
}

impl FileChange {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("path", Json::string(&self.path)),
            ("display_path", Json::string(&self.display_path)),
            ("change", Json::string(&self.change)),
            ("inside_workspace", Json::from(self.inside_workspace)),
            ("source", Json::string(&self.source)),
            ("old_sha256", Json::from(self.old_sha256.clone())),
            ("new_sha256", Json::from(self.new_sha256.clone())),
            ("added", Json::from(self.added)),
            ("removed", Json::from(self.removed)),
            (
                "hunks",
                Json::Array(self.hunks.iter().map(Hunk::to_json).collect()),
            ),
            (
                "policy",
                self.policy
                    .as_ref()
                    .map(PolicyOutcome::to_json)
                    .unwrap_or(Json::Null),
            ),
            ("applied", Json::from(self.applied)),
            ("error", Json::from(self.error.clone())),
            ("command", Json::from(self.command.clone())),
        ])
    }

    pub fn from_json(value: &Json) -> Result<Self, String> {
        let hunks = value
            .get("hunks")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(Hunk::from_json)
                    .collect::<Result<Vec<_>, String>>()
            })
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            path: required(value, "path")?,
            display_path: required(value, "display_path")?,
            change: required(value, "change")?,
            inside_workspace: value
                .get("inside_workspace")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            source: string_or(value, "source", "session"),
            old_sha256: value
                .get("old_sha256")
                .and_then(Json::as_str)
                .map(str::to_string),
            new_sha256: value
                .get("new_sha256")
                .and_then(Json::as_str)
                .map(str::to_string),
            added: value.get("added").and_then(Json::as_u32).unwrap_or(0),
            removed: value.get("removed").and_then(Json::as_u32).unwrap_or(0),
            hunks,
            policy: value
                .get("policy")
                .filter(|value| value.as_object().is_some())
                .map(PolicyOutcome::from_json),
            applied: value
                .get("applied")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            error: value
                .get("error")
                .and_then(Json::as_str)
                .map(str::to_string),
            command: value
                .get("command")
                .and_then(Json::as_str)
                .map(str::to_string),
        })
    }
}

pub fn build_changes(
    workspace: &Path,
    snapshot: &Snapshot,
    proposals: &[OutsideProposal],
) -> Result<Vec<FileChange>, CodingError> {
    let current = snapshot::current_files(workspace)?;
    let mut changes = session_changes(workspace, snapshot, &current);
    changes.extend(outside_changes(workspace, proposals));
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(changes)
}

fn session_changes(
    workspace: &Path,
    snapshot: &Snapshot,
    current: &BTreeMap<String, Vec<u8>>,
) -> Vec<FileChange> {
    let mut paths: Vec<&String> = snapshot.files.keys().chain(current.keys()).collect();
    paths.sort();
    paths.dedup();
    let mut changes = Vec::new();
    for relative in paths {
        let old = snapshot.files.get(relative);
        let new = current.get(relative);
        if old == new {
            continue;
        }
        let absolute = workspace.join(relative);
        changes.push(make_change(
            &absolute.to_string_lossy(),
            relative,
            old.map(Vec::as_slice),
            new.map(Vec::as_slice),
            true,
            "session",
            None,
        ));
    }
    changes
}

fn outside_changes(workspace: &Path, proposals: &[OutsideProposal]) -> Vec<FileChange> {
    let mut pending: BTreeMap<String, Pending> = BTreeMap::new();
    for proposal in proposals {
        let Some(raw_path) = &proposal.path else {
            continue;
        };
        let target =
            crate::supervisor::coding::permission::resolve_target_path(workspace, raw_path);
        let key = target.to_string_lossy().to_string();
        let entry = pending.entry(key.clone()).or_insert_with(|| Pending {
            target: target.clone(),
            old: std::fs::read(&target).ok(),
            new: std::fs::read(&target).ok(),
            error: None,
            command: None,
        });
        apply_proposal(entry, &proposal.kind);
    }
    pending
        .into_iter()
        .map(|(key, item)| {
            let display = item.target.to_string_lossy().to_string();
            make_change_with_command(
                &key,
                &display,
                item.old.as_deref(),
                item.new.as_deref(),
                false,
                "outside_attempt",
                item.error,
                item.command,
            )
        })
        .collect()
}

struct Pending {
    target: PathBuf,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
    error: Option<String>,
    command: Option<String>,
}

fn apply_proposal(entry: &mut Pending, kind: &OutsideKind) {
    match kind {
        OutsideKind::Write { content } => {
            entry.new = Some(content.as_bytes().to_vec());
        }
        OutsideKind::Edit {
            old_string,
            new_string,
        } => {
            let old_text = entry
                .old
                .as_deref()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            if old_string.is_empty() || !old_text.contains(old_string) {
                entry.error = Some("edit old_string not found in the target file".to_string());
                return;
            }
            let replaced = old_text.replacen(old_string, new_string, 1);
            entry.new = Some(replaced.into_bytes());
        }
        OutsideKind::Command { command } => {
            entry.command = Some(command.clone());
            entry.error = Some(
                "outside shell write proposal is recorded; it cannot be applied from hunks"
                    .to_string(),
            );
        }
    }
}

fn make_change(
    path: &str,
    display: &str,
    old: Option<&[u8]>,
    new: Option<&[u8]>,
    inside_workspace: bool,
    source: &str,
    error: Option<String>,
) -> FileChange {
    make_change_with_command(
        path,
        display,
        old,
        new,
        inside_workspace,
        source,
        error,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn make_change_with_command(
    path: &str,
    display: &str,
    old: Option<&[u8]>,
    new: Option<&[u8]>,
    inside_workspace: bool,
    source: &str,
    error: Option<String>,
    command: Option<String>,
) -> FileChange {
    let kind = match (old, new) {
        (None, Some(_)) => "created",
        (Some(_), None) => "deleted",
        _ => "modified",
    };
    let old_sha = old.map(sha256::sha256_hex);
    let new_sha = new.map(sha256::sha256_hex);
    let mut error = error;
    let (hunks, added, removed) = match (old, new) {
        (Some(old_bytes), Some(new_bytes)) => text_hunks(old_bytes, new_bytes, &mut error),
        (None, Some(new_bytes)) => text_hunks(b"", new_bytes, &mut error),
        (Some(old_bytes), None) => text_hunks(old_bytes, b"", &mut error),
        (None, None) => (Vec::new(), 0, 0),
    };
    FileChange {
        path: path.to_string(),
        display_path: display.to_string(),
        change: kind.to_string(),
        inside_workspace,
        source: source.to_string(),
        old_sha256: old_sha,
        new_sha256: new_sha,
        added,
        removed,
        hunks,
        policy: None,
        applied: false,
        error,
        command,
    }
}

fn text_hunks(old: &[u8], new: &[u8], error: &mut Option<String>) -> (Vec<Hunk>, u32, u32) {
    let Ok(old_text) = std::str::from_utf8(old) else {
        *error = Some("binary file change cannot be applied from text hunks".to_string());
        return (Vec::new(), 0, 0);
    };
    let Ok(new_text) = std::str::from_utf8(new) else {
        *error = Some("binary file change cannot be applied from text hunks".to_string());
        return (Vec::new(), 0, 0);
    };
    let hunks = hunks::make_hunks(old_text, new_text);
    let (added, removed) = hunks::added_removed(&hunks);
    (hunks, added, removed)
}

fn required(value: &Json, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("artifact change is missing {key}"))
}

fn string_or(value: &Json, key: &str, default: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or(default)
        .to_string()
}
