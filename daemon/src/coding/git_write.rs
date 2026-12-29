//! Explicit local Git writes: worktrees and user-requested commits.

use std::path::Path;

use super::error::CodingError;
use super::git::GitFile;
use super::git_run::{GIT_TIMEOUT, run_git};

pub fn worktree_add(
    repo_root: &Path,
    path: &Path,
    branch: &str,
    base: &str,
) -> Result<(), CodingError> {
    validate_branch(branch)?;
    if path.exists() {
        return Err(CodingError::new(
            "workspace_exists",
            format!("worktree path {} already exists", path.display()),
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| CodingError::new("git_failed", error.to_string()))?;
    }
    let path_text = path.to_string_lossy().to_string();
    let output = run_git(
        repo_root,
        &["worktree", "add", "-b", branch, &path_text, base],
        GIT_TIMEOUT,
    );
    if output.success {
        Ok(())
    } else {
        Err(CodingError::new(
            "git_failed",
            format!("git worktree add failed: {}", output.stderr.trim()),
        ))
    }
}

pub fn validate_branch(branch: &str) -> Result<(), CodingError> {
    let valid = !branch.is_empty()
        && branch.len() <= 80
        && !branch.starts_with('-')
        && !branch.contains("..")
        && !branch
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0] == b'@' && pair[1] == 123)
        && !branch.ends_with('/')
        && branch
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '-' | '_' | '.'));
    if valid {
        Ok(())
    } else {
        Err(CodingError::new(
            "invalid_worktree",
            "branch name must be a safe local git branch name",
        ))
    }
}

pub fn commit(
    workspace: &Path,
    message: &str,
    paths: Option<&[String]>,
) -> Result<String, CodingError> {
    let text = validate_commit_message(message)?;
    validate_commit_paths(workspace, paths)?;
    let add = add_args(paths);
    let add_args: Vec<&str> = add.iter().map(String::as_str).collect();
    let staged = run_git(workspace, &add_args, GIT_TIMEOUT);
    if !staged.success {
        return Err(CodingError::new(
            "git_failed",
            format!("git add failed: {}", staged.stderr.trim()),
        ));
    }
    let output = run_git(workspace, &["commit", "-m", text], GIT_TIMEOUT);
    if !output.success {
        return Err(CodingError::new(
            "git_failed",
            format!("git commit failed: {}", output.stderr.trim()),
        ));
    }
    Ok(output.stdout.trim().chars().take(200).collect())
}

fn validate_commit_message(message: &str) -> Result<&str, CodingError> {
    let text = message.trim();
    if text.is_empty() || text.len() > 2000 {
        return Err(CodingError::invalid(
            "commit message must be 1 to 2000 bytes",
        ));
    }
    Ok(text)
}

fn validate_commit_paths(workspace: &Path, paths: Option<&[String]>) -> Result<(), CodingError> {
    let Some(paths) = paths else {
        return Ok(());
    };
    for path in paths {
        if crate::coding::permission::check_inside(workspace, path).is_err() {
            return Err(CodingError::invalid("commit path is outside the workspace"));
        }
    }
    Ok(())
}

fn add_args(paths: Option<&[String]>) -> Vec<String> {
    match paths {
        Some(paths) => {
            let mut args = vec!["add".to_string(), "--".to_string()];
            args.extend(paths.iter().cloned());
            args
        }
        None => vec!["add".to_string(), "-A".to_string()],
    }
}

pub fn file_hashes(workspace: &Path, files: &[GitFile]) -> Vec<(String, String)> {
    files
        .iter()
        .filter_map(|file| {
            let bytes = std::fs::read(workspace.join(&file.path)).ok()?;
            Some((file.path.clone(), crate::sha256::sha256_hex(&bytes)))
        })
        .collect()
}
