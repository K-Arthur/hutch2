//! Workspace path validation and registry persistence helpers.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};

use super::error::CodingError;
use super::workspace::WorkspaceRecord;

pub(crate) fn validate_workspace(raw: &str) -> Result<PathBuf, CodingError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CodingError::new(
            "workspace_missing",
            "a workspace path is required",
        ));
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err(CodingError::new(
            "workspace_not_absolute",
            format!("workspace {} must be an absolute path", path.display()),
        ));
    }
    let canonical = std::fs::canonicalize(path).map_err(|error| {
        CodingError::new(
            "workspace_missing",
            format!("workspace {} is not accessible: {error}", path.display()),
        )
    })?;
    if !canonical.is_dir() {
        return Err(CodingError::new(
            "workspace_not_directory",
            format!("workspace {} is not a directory", canonical.display()),
        ));
    }
    std::fs::read_dir(&canonical).map_err(|error| {
        CodingError::new(
            "workspace_not_readable",
            format!("workspace {} cannot be read: {error}", canonical.display()),
        )
    })?;
    probe_writable(&canonical)?;
    Ok(canonical)
}

fn probe_writable(path: &Path) -> Result<(), CodingError> {
    let probe = path.join(format!(".hutch-coding-probe-{}", std::process::id()));
    let outcome = std::fs::File::create(&probe).and_then(|mut file| {
        file.write_all(b"hutch coding probe\n")?;
        file.sync_all()
    });
    let _ = std::fs::remove_file(&probe);
    outcome.map_err(|error| {
        CodingError::new(
            "workspace_not_writable",
            format!("workspace {} is not writable: {error}", path.display()),
        )
    })
}

pub(crate) fn load_file(path: &Path) -> Vec<WorkspaceRecord> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(value) = json::parse(&text) else {
        return Vec::new();
    };
    value
        .get("workspaces")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(WorkspaceRecord::from_json)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn folder_name(path: &Path) -> String {
    path.file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("Workspace")
        .to_string()
}

pub(crate) fn short_hash(value: &str) -> String {
    crate::sha256::sha256_hex(value.as_bytes())
        .chars()
        .take(12)
        .collect()
}
