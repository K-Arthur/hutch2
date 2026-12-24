//! Workspace confinement for verification argv commands. Verification runs
//! commands without a shell, so each argument is checked directly: shell
//! indirection is rejected and path-like arguments must resolve inside the
//! workspace (including symlinks and `..` segments).

use std::path::{Component, Path, PathBuf};

pub(super) fn command_confinement(workspace: &Path, command: &[String]) -> Result<(), String> {
    for token in command {
        if token.contains('`')
            || token.contains("$(")
            || token.contains('\n')
            || token.contains('\r')
        {
            return Err("the command uses shell indirection outside the workspace".to_string());
        }
        if looks_like_path(token) && !path_inside(workspace, token) {
            return Err(format!("path {token} is outside the workspace"));
        }
    }
    Ok(())
}

fn looks_like_path(token: &str) -> bool {
    if token.starts_with('-') || (token.contains('=') && !token.starts_with('/')) {
        return false;
    }
    let text = token.trim_matches(['"', '\'']);
    text.starts_with('/')
        || text.starts_with("~/")
        || text.contains('/')
        || text.split('/').any(|part| part == "..")
}

fn path_inside(workspace: &Path, raw: &str) -> bool {
    let Some(candidate) = lexical_path(workspace, raw) else {
        return false;
    };
    let Some(canonical) = canonical_lenient(&candidate) else {
        return false;
    };
    let root = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf());
    canonical.starts_with(root)
}

fn lexical_path(workspace: &Path, raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    let text = trimmed.strip_prefix("file://").unwrap_or(trimmed);
    if text.is_empty() || text.starts_with('~') {
        return None;
    }
    let raw_path = Path::new(text);
    let joined = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        workspace.join(raw_path)
    };
    normalize(&joined)
}

fn normalize(path: &Path) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    Some(normalized)
}

fn canonical_lenient(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return std::fs::canonicalize(path).ok();
    }
    let mut ancestor = path.to_path_buf();
    let mut tail = Vec::new();
    while !ancestor.exists() {
        let name = ancestor.file_name()?.to_os_string();
        tail.push(name);
        if !ancestor.pop() {
            return None;
        }
    }
    let mut canonical = std::fs::canonicalize(&ancestor).ok()?;
    for part in tail.into_iter().rev() {
        canonical.push(part);
    }
    Some(canonical)
}
