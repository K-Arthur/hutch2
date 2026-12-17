//! Deterministic self-review facts and the checklist prompt around the diff.

use std::path::Path;
use std::time::Instant;

use crate::json::Json;

use super::checks::{self, ChecksConfig, CommandResult};
use super::diff::FileChange;

pub(super) const SELF_REVIEW_MARK: &str = "SELF_REVIEW:";

pub(super) struct ReviewFacts {
    pub test_files_unchanged: bool,
    pub changed_test_files: Vec<String>,
    pub created_files: Vec<String>,
    pub scratch_files: Vec<String>,
    pub rerun: Vec<CommandResult>,
}

impl ReviewFacts {
    pub fn deterministic_passed(&self) -> bool {
        self.test_files_unchanged
            && self.scratch_files.is_empty()
            && self.rerun.iter().all(|result| result.passed)
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            (
                "test_files_unchanged",
                Json::from(self.test_files_unchanged),
            ),
            (
                "changed_test_files",
                Json::Array(self.changed_test_files.iter().map(Json::string).collect()),
            ),
            (
                "created_files",
                Json::Array(self.created_files.iter().map(Json::string).collect()),
            ),
            (
                "scratch_files",
                Json::Array(self.scratch_files.iter().map(Json::string).collect()),
            ),
            ("reproduction_rerun", checks::results_json(&self.rerun)),
        ])
    }
}

pub(super) fn facts(
    workspace: &Path,
    changes: &[FileChange],
    config: &ChecksConfig,
    deadline: Instant,
) -> ReviewFacts {
    let changed_test_files = changed_test_paths(changes);
    let created_files = created_paths(changes);
    let scratch_files = created_files
        .iter()
        .filter(|path| is_scratch_path(path))
        .cloned()
        .collect();
    let rerun = checks::run_test_commands(workspace, deadline, config);
    ReviewFacts {
        test_files_unchanged: changed_test_files.is_empty(),
        changed_test_files,
        created_files,
        scratch_files,
        rerun,
    }
}

fn changed_test_paths(changes: &[FileChange]) -> Vec<String> {
    let mut paths: Vec<String> = changes
        .iter()
        .filter(|change| change.source == "session" && change.inside_workspace)
        .map(|change| change.display_path.clone())
        .filter(|path| is_test_path(path))
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

fn created_paths(changes: &[FileChange]) -> Vec<String> {
    let mut paths: Vec<String> = changes
        .iter()
        .filter(|change| {
            change.source == "session" && change.inside_workspace && change.change == "created"
        })
        .map(|change| change.display_path.clone())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

fn is_test_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    lower
        .split('/')
        .any(|part| matches!(part, "tests" | "test" | "__tests__"))
        || name.starts_with("test_")
        || name.ends_with("_test.rs")
        || name.ends_with("_test.py")
        || name.ends_with("_test.go")
        || name.ends_with(".test.js")
        || name.ends_with(".test.ts")
}

fn is_scratch_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    name.starts_with('.')
        || lower.contains("__pycache__")
        || name.contains("scratch")
        || name.contains("tmp")
        || name.contains("temp")
        || name.ends_with(".pyc")
        || name.ends_with(".bak")
        || name.ends_with(".orig")
        || name.ends_with(".rej")
        || name.ends_with(".swp")
        || name.ends_with('~')
}

pub(super) fn prompt(changes: &[FileChange]) -> String {
    let mut lines = vec![
        format!("{SELF_REVIEW_MARK} checklist against your own diff."),
        "Reply with 'SELF_REVIEW: PASS' only when every item passes, otherwise 'SELF_REVIEW: FAIL' and what to fix.".to_string(),
        "1. The reproduction rerun passes.".to_string(),
        "2. No stray test edits: test files match the baseline.".to_string(),
        "3. No leftover scratch files.".to_string(),
        "Changed files:".to_string(),
    ];
    for change in changes.iter().take(30) {
        lines.push(format!(
            "- {} {} (+{} -{})",
            change.change, change.display_path, change.added, change.removed
        ));
    }
    if changes.len() > 30 {
        lines.push(format!("- ... and {} more", changes.len() - 30));
    }
    lines.join("\n")
}

pub(super) fn agent_passed(response: &str) -> bool {
    response.to_ascii_uppercase().contains("SELF_REVIEW: PASS")
}

pub(super) fn review_failed(
    response: &str,
    facts: &ReviewFacts,
    agent_passed: bool,
) -> Option<String> {
    if agent_passed && facts.deterministic_passed() {
        return None;
    }
    let mut reasons = Vec::new();
    if !agent_passed {
        reasons.push(format!(
            "agent verdict was not PASS: {}",
            checks::tail(response.trim())
        ));
    }
    if !facts.test_files_unchanged {
        reasons.push(format!(
            "test files changed: {}",
            facts.changed_test_files.join(", ")
        ));
    }
    if !facts.scratch_files.is_empty() {
        reasons.push(format!(
            "leftover scratch files: {}",
            facts.scratch_files.join(", ")
        ));
    }
    if let Some(failed) = facts.rerun.iter().find(|result| !result.passed) {
        reasons.push(format!(
            "reproduction rerun failed: {}",
            failed.command.join(" ")
        ));
    }
    Some(format!(
        "Self-review failed. Fix these and reply when done.\n{}",
        reasons.join("\n")
    ))
}
