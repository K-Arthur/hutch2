//! Argv-only Git inspection and worktree helpers for coding workspaces.
//!
//! Hutch never edits `.git` internals and never resets, cleans or switches a
//! repository on the user's behalf. Every command is an explicit argv list
//! against the selected workspace root with bounded output and timeouts.

use std::path::{Path, PathBuf};

use super::git_run::{GIT_TIMEOUT, run_git};

pub use super::git_diff::diff_payload;
pub use super::git_write::{commit, file_hashes, worktree_add};

pub struct GitSummary {
    pub is_repo: bool,
    pub root: Option<PathBuf>,
    pub prefix: String,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub clean: bool,
    pub files: Vec<GitFile>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct GitFile {
    pub path: String,
    pub change: String,
    pub added: u32,
    pub removed: u32,
    pub patch: String,
    pub outside_change: bool,
}

pub fn inspect(workspace: &Path) -> GitSummary {
    let inside = run_git(
        workspace,
        &["rev-parse", "--is-inside-work-tree"],
        GIT_TIMEOUT,
    );
    if !inside.success || inside.stdout.trim() != "true" {
        return empty_summary(workspace, None);
    }
    let root = run_git(workspace, &["rev-parse", "--show-toplevel"], GIT_TIMEOUT)
        .stdout
        .trim()
        .to_string();
    let root = (!root.is_empty()).then(|| PathBuf::from(root));
    let prefix = run_git(workspace, &["rev-parse", "--show-prefix"], GIT_TIMEOUT)
        .stdout
        .trim()
        .to_string();
    let status = run_git(
        workspace,
        &["status", "--porcelain=v1", "-z", "--branch", "--", "."],
        GIT_TIMEOUT,
    );
    if !status.success {
        let mut summary = empty_summary(workspace, root);
        summary.error = Some(status.stderr.trim().to_string());
        return summary;
    }
    let mut summary = parse_status(&status.stdout, &prefix);
    summary.is_repo = true;
    summary.root = root;
    summary.prefix = prefix;
    summary.head = commit_head(workspace);
    summary.clean = summary.files.is_empty();
    let nums = numstat(workspace);
    for file in &mut summary.files {
        if let Some((added, removed)) = nums.get(&file.path) {
            file.added = *added;
            file.removed = *removed;
        }
    }
    summary
}

fn empty_summary(workspace: &Path, root: Option<PathBuf>) -> GitSummary {
    let _ = workspace;
    GitSummary {
        is_repo: false,
        root,
        prefix: String::new(),
        branch: None,
        head: None,
        ahead: 0,
        behind: 0,
        clean: true,
        files: Vec::new(),
        error: None,
    }
}

fn commit_head(workspace: &Path) -> Option<String> {
    let output = run_git(workspace, &["rev-parse", "--short", "HEAD"], GIT_TIMEOUT);
    let value = output.stdout.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn parse_status(text: &str, prefix: &str) -> GitSummary {
    let mut summary = empty_summary(Path::new("."), None);
    let mut fields = text.split('\0');
    if let Some(branch_line) = fields.next() {
        parse_branch(branch_line.trim_start_matches("## "), &mut summary);
    }
    for entry in fields {
        if entry.len() < 3 {
            continue;
        }
        let code = &entry[..2];
        let raw_path = &entry[3..];
        let path = match raw_path.strip_prefix(prefix) {
            Some(rest) if !prefix.is_empty() => rest.to_string(),
            Some(_) => raw_path.to_string(),
            None => continue,
        };
        if path.is_empty() || raw_path.is_empty() {
            continue;
        }
        let change = classify(code);
        summary.files.push(GitFile {
            path,
            change,
            added: 0,
            removed: 0,
            patch: String::new(),
            outside_change: false,
        });
    }
    summary
}

fn parse_branch(line: &str, summary: &mut GitSummary) {
    let mut parts = line.splitn(2, "...");
    summary.branch = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if let Some(rest) = parts.next()
        && let Some(start) = rest.find('[')
        && let Some(end) = rest.rfind(']')
    {
        for token in rest[start + 1..end].split(',') {
            let token = token.trim();
            if let Some(value) = token.strip_prefix("ahead ") {
                summary.ahead = value.parse().unwrap_or(0);
            } else if let Some(value) = token.strip_prefix("behind ") {
                summary.behind = value.parse().unwrap_or(0);
            }
        }
    }
    if summary.branch.as_deref() == Some("HEAD (no branch)") {
        summary.branch = Some("detached".to_string());
    }
}

pub(crate) fn classify(code: &str) -> String {
    if code.contains('U') || code == "AA" || code == "DD" {
        return "conflicted".to_string();
    }
    if code.contains('?') {
        return "untracked".to_string();
    }
    if code.contains('A') {
        return "added".to_string();
    }
    if code.contains('D') {
        return "deleted".to_string();
    }
    if code.contains('R') || code.contains('C') {
        return "renamed".to_string();
    }
    if code.contains('M') || code.contains('T') {
        return "modified".to_string();
    }
    "modified".to_string()
}

fn numstat(workspace: &Path) -> std::collections::BTreeMap<String, (u32, u32)> {
    let output = run_git(
        workspace,
        &["diff", "--numstat", "--relative", "--"],
        GIT_TIMEOUT,
    );
    let mut map = std::collections::BTreeMap::new();
    for line in output.stdout.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() != 3 {
            continue;
        }
        let added = parts[0].parse().unwrap_or(0);
        let removed = parts[1].parse().unwrap_or(0);
        map.insert(parts[2].to_string(), (added, removed));
    }
    map
}

#[cfg(test)]
#[path = "git_tests.rs"]
mod tests;
