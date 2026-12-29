//! Git diff rendering and bounded patch output.

use std::path::Path;

use crate::json::Json;

use super::git::{GitFile, GitSummary};
use super::git_run::{GIT_TIMEOUT, run_git};

const MAX_PATCH_BYTES: usize = 256 * 1024;

pub fn changes(workspace: &Path, summary: &GitSummary) -> Vec<GitFile> {
    let tracked = run_git(
        workspace,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--relative",
            "--",
        ],
        GIT_TIMEOUT,
    );
    let sections = split_patch(&tracked.stdout);
    let mut files = Vec::new();
    let mut total = 0usize;
    for file in &summary.files {
        let patch = sections.get(&file.path).cloned().unwrap_or_default();
        let (patch, added, removed) = bounded_patch(&patch, &file.change, file.added, file.removed);
        let patch = if file.change == "untracked" || patch.is_empty() {
            untracked_patch(workspace, file)
        } else {
            patch
        };
        if total + patch.len() > MAX_PATCH_BYTES {
            files.push(GitFile {
                path: file.path.clone(),
                change: file.change.clone(),
                added,
                removed,
                patch: String::new(),
                outside_change: false,
            });
            continue;
        }
        total += patch.len();
        files.push(GitFile {
            path: file.path.clone(),
            change: file.change.clone(),
            added,
            removed,
            patch,
            outside_change: false,
        });
    }
    files
}

fn split_patch(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    let mut current: Option<(String, String)> = None;
    for line in text.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            if let Some((path, patch)) = current.take() {
                map.insert(path, patch);
            }
            let path = line
                .split_whitespace()
                .last()
                .unwrap_or("")
                .trim_start_matches("b/")
                .to_string();
            current = Some((path, line.to_string()));
        } else if let Some((_, patch)) = current.as_mut() {
            patch.push_str(line);
        }
    }
    if let Some((path, patch)) = current {
        map.insert(path, patch);
    }
    map
}

fn bounded_patch(patch: &str, change: &str, added: u32, removed: u32) -> (String, u32, u32) {
    if patch.len() <= MAX_PATCH_BYTES {
        return (patch.to_string(), added, removed);
    }
    let mut text = patch.chars().take(MAX_PATCH_BYTES).collect::<String>();
    text.push_str("\n… diff truncated …\n");
    let _ = change;
    (text, added, removed)
}

fn untracked_patch(workspace: &Path, file: &GitFile) -> String {
    let path = workspace.join(&file.path);
    let output = run_git(
        workspace,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-index",
            "--",
            "/dev/null",
            &path.to_string_lossy(),
        ],
        GIT_TIMEOUT,
    );
    output.stdout
}

pub fn diff_payload(workspace: &Path, summary: &GitSummary) -> Json {
    let files = changes(workspace, summary);
    let mut unified = String::new();
    for file in &files {
        unified.push_str(&file.patch);
    }
    Json::object(vec![
        ("is_repo", Json::from(summary.is_repo)),
        ("branch", Json::from(summary.branch.clone())),
        ("head", Json::from(summary.head.clone())),
        ("ahead", Json::from(summary.ahead)),
        ("behind", Json::from(summary.behind)),
        ("clean", Json::from(summary.clean)),
        ("outside_edits", Json::from(false)),
        (
            "files",
            Json::Array(
                files
                    .iter()
                    .map(|file| {
                        Json::object(vec![
                            ("path", Json::string(&file.path)),
                            ("change", Json::string(&file.change)),
                            ("added", Json::from(file.added)),
                            ("removed", Json::from(file.removed)),
                            ("patch", Json::string(&file.patch)),
                            ("outside_change", Json::from(file.outside_change)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("unified_diff", Json::string(unified)),
    ])
}
