//! App-private cache of the last fetched public approval record.
//!
//! S3.5 re-reads an approval before confirming a decision. When the desktop is
//! unreachable the sheet still needs the last record the phone saw to validate
//! the offered option and force confirmation before queueing the intent in the
//! durable outbox. Private approvals are never cached here. Files are written
//! atomically under `<app data>/mobile/approvals/<approval_id>.json`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Directory holding cached public approval records.
pub fn cache_dir(app_data: &Path) -> PathBuf {
    app_data.join("mobile").join("approvals")
}

/// Path of one cached approval record.
pub fn approval_path(app_data: &Path, approval_id: &str) -> PathBuf {
    cache_dir(app_data).join(format!("{approval_id}.json"))
}

/// Save the last public approval record fetched for the sheet.
pub fn save(app_data: &Path, approval: &Value) -> Result<(), String> {
    let id = approval
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "the approval record has no id".to_string())?;
    validate_id(id)?;
    if id.starts_with("private-") {
        return Err("private approvals are not cached on this phone".to_string());
    }
    let path = approval_path(app_data, id);
    let parent = path
        .parent()
        .ok_or_else(|| "approval cache path has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create the approval cache folder: {error}"))?;
    let text = serde_json::to_string_pretty(approval)
        .map_err(|error| format!("cannot serialize the cached approval: {error}"))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text + "\n")
        .map_err(|error| format!("cannot write the cached approval: {error}"))?;
    fs::rename(&temporary, &path)
        .map_err(|error| format!("cannot replace the cached approval: {error}"))
}

/// Load a cached public approval record, rejecting malformed or mismatched files.
pub fn load(app_data: &Path, approval_id: &str) -> Result<Option<Value>, String> {
    validate_id(approval_id)?;
    if approval_id.starts_with("private-") {
        return Ok(None);
    }
    let path = approval_path(app_data, approval_id);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read the cached approval: {error}")),
    };
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("the cached approval is malformed: {error}"))?;
    if value.get("id").and_then(Value::as_str) != Some(approval_id) {
        return Err("the cached approval belongs to another approval".to_string());
    }
    Ok(Some(value))
}

/// Remove every cached approval record, used when the phone is unpaired.
pub fn clear(app_data: &Path) -> Result<(), String> {
    match fs::remove_dir_all(cache_dir(app_data)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot clear the approval cache: {error}")),
    }
}

fn validate_id(approval_id: &str) -> Result<(), String> {
    let valid = !approval_id.is_empty()
        && approval_id.len() <= 128
        && approval_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if valid {
        Ok(())
    } else {
        Err("the approval id is malformed".to_string())
    }
}
