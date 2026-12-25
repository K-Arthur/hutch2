//! Shared JSON, identifier, timestamp and path helpers for Creator Studio.
//! Every helper returns the same `(status, code, message)` error shape as the
//! media routes so HTTP reporting stays uniform.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::Json;

pub type RouteError = (u16, String, String);

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn error(status: u16, code: &str, message: impl Into<String>) -> RouteError {
    (status, code.to_string(), message.into())
}

pub fn bad_request(code: &str, message: impl Into<String>) -> RouteError {
    error(400, code, message)
}

pub fn not_found(code: &str, message: impl Into<String>) -> RouteError {
    error(404, code, message)
}

pub fn conflict(code: &str, message: impl Into<String>) -> RouteError {
    error(409, code, message)
}

pub fn as_object<'a>(value: &'a Json, what: &str) -> Result<&'a [(String, Json)], RouteError> {
    value
        .as_object()
        .ok_or_else(|| bad_request("invalid_request", format!("{what} must be an object")))
}

pub fn string_field(value: &Json, key: &str, what: &str) -> Result<String, RouteError> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| bad_request("invalid_field", format!("{what}.{key} must be a string")))
}

pub fn optional_string(value: &Json, key: &str, what: &str) -> Result<Option<String>, RouteError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(bad_request(
            "invalid_field",
            format!("{what}.{key} must be a string"),
        )),
    }
}

pub fn optional_bool(value: &Json, key: &str, what: &str) -> Result<Option<bool>, RouteError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(bad_request(
            "invalid_field",
            format!("{what}.{key} must be a boolean"),
        )),
    }
}

pub fn optional_u64(value: &Json, key: &str, what: &str) -> Result<Option<u64>, RouteError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(item) => item.as_u64().map(Some).ok_or_else(|| {
            bad_request(
                "invalid_field",
                format!("{what}.{key} must be a non-negative integer"),
            )
        }),
    }
}

pub fn set(value: &mut Json, key: &str, replacement: Json) {
    if let Json::Object(entries) = value {
        if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
            entry.1 = replacement;
        } else {
            entries.push((key.to_string(), replacement));
        }
    }
}

pub fn remove(value: &mut Json, key: &str) -> Option<Json> {
    if let Json::Object(entries) = value
        && let Some(index) = entries.iter().position(|(name, _)| name == key)
    {
        return Some(entries.remove(index).1);
    }
    None
}

pub fn reject_unknown(value: &Json, allowed: &[&str], what: &str) -> Result<(), RouteError> {
    let entries = as_object(value, what)?;
    for (key, _) in entries {
        if !allowed.contains(&key.as_str()) {
            return Err(bad_request(
                "invalid_request",
                format!("{what}: unknown field {key}"),
            ));
        }
    }
    Ok(())
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
}

pub fn next_id(prefix: &str) -> String {
    let counter = ID_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("{prefix}_{}_{}", crate::time::unix_millis(), counter)
}

pub fn valid_sha256_hex(value: &str) -> bool {
    let digest = value.strip_prefix("sha256:").unwrap_or(value);
    digest.len() == 64 && digest.chars().all(|ch| ch.is_ascii_hexdigit())
}

pub fn safe_relative_path(raw: &str) -> bool {
    if raw.trim().is_empty()
        || raw.len() > 400
        || raw.contains('\0')
        || raw.contains("://")
        || raw.starts_with('-')
    {
        return false;
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return false;
    }
    path.components()
        .all(|component| matches!(component, Component::Normal(_)))
        && path.extension().is_some()
}

/// Resolve a workspace-relative output or media path without allowing escapes.
pub fn resolve_workspace_path(
    workspace: &Path,
    raw: &str,
    what: &str,
) -> Result<PathBuf, RouteError> {
    if !safe_relative_path(raw) {
        return Err(bad_request(
            "invalid_path",
            format!("{what} must be a safe relative path"),
        ));
    }
    let root = std::fs::canonicalize(workspace).map_err(|err| {
        error(
            503,
            "workspace_unavailable",
            format!("workspace is not accessible: {err}"),
        )
    })?;
    let joined = root.join(raw);
    let canonical = std::fs::canonicalize(&joined)
        .map_err(|_| not_found("media_missing", format!("{what} does not exist: {raw}")))?;
    if !canonical.starts_with(&root) || !canonical.is_file() {
        return Err(bad_request(
            "path_outside_workspace",
            format!("{what} resolves outside the workspace"),
        ));
    }
    Ok(canonical)
}

pub fn slug(value: &str, fallback: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed
    }
}

pub fn now_rfc3339() -> String {
    crate::time::now_rfc3339()
}

pub fn parse_utc(value: &str) -> Result<i64, String> {
    crate::scheduler::parse_utc(value)
}

pub fn format_utc(epoch: i64) -> String {
    crate::scheduler::format_utc(epoch)
}

pub fn add_seconds(timestamp: &str, seconds: u64) -> Option<String> {
    crate::time::add_seconds(timestamp, seconds)
}
