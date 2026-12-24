//! JSON and workspace-path helpers for the media service.

use std::path::{Component, Path, PathBuf};

use crate::json::Json;
use crate::media::RouteError;

pub fn error(status: u16, code: &str, message: impl Into<String>) -> RouteError {
    (status, code.to_string(), message.into())
}

pub fn bad_request(code: &str, message: impl Into<String>) -> RouteError {
    error(400, code, message)
}

pub fn as_object<'a>(value: &'a Json, what: &str) -> Result<&'a [(String, Json)], RouteError> {
    value
        .as_object()
        .ok_or_else(|| bad_request("invalid_request", format!("{what} must be an object")))
}

pub fn get<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    value.get(key)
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

pub fn u64_field(value: &Json, key: &str, what: &str) -> Result<u64, RouteError> {
    value.get(key).and_then(Json::as_u64).ok_or_else(|| {
        bad_request(
            "invalid_field",
            format!("{what}.{key} must be a non-negative integer"),
        )
    })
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

pub fn optional_f64(value: &Json, key: &str, what: &str) -> Result<Option<f64>, RouteError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(item) => item
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Some)
            .ok_or_else(|| {
                bad_request(
                    "invalid_field",
                    format!("{what}.{key} must be a finite number"),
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
                "invalid_project",
                format!("{what}: unknown field {key}"),
            ));
        }
    }
    Ok(())
}

pub fn workspace_root(workspace: &Path) -> Result<PathBuf, RouteError> {
    std::fs::canonicalize(workspace).map_err(|err| {
        error(
            503,
            "workspace_unavailable",
            format!("workspace {} is not accessible: {err}", workspace.display()),
        )
    })
}

pub fn resolve_workspace_file(
    workspace: &Path,
    raw: &str,
    what: &str,
) -> Result<PathBuf, RouteError> {
    if raw.trim().is_empty() || raw.contains('\0') || raw.contains("://") || raw.starts_with('-') {
        return Err(error(
            400,
            "path_outside_workspace",
            format!("{what} path is malformed"),
        ));
    }
    let root = workspace_root(workspace)?;
    let candidate = Path::new(raw);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        let mut relative = PathBuf::new();
        for component in candidate.components() {
            match component {
                Component::Normal(part) => relative.push(part),
                _ => {
                    return Err(error(
                        400,
                        "path_outside_workspace",
                        format!("{what} must not contain traversal components"),
                    ));
                }
            }
        }
        root.join(relative)
    };
    let canonical = std::fs::canonicalize(&joined).map_err(|_| {
        error(
            404,
            "source_missing",
            format!("{what} does not exist: {raw}"),
        )
    })?;
    if !canonical.starts_with(&root) || !canonical.is_file() {
        return Err(error(
            400,
            "path_outside_workspace",
            format!("{what} resolves outside the workspace: {raw}"),
        ));
    }
    Ok(canonical)
}

pub fn relative_to_workspace(workspace: &Path, path: &Path) -> Result<String, RouteError> {
    let root = workspace_root(workspace)?;
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let relative = canonical.strip_prefix(&root).map_err(|_| {
        error(
            400,
            "path_outside_workspace",
            "path is outside the configured workspace",
        )
    })?;
    Ok(relative.to_string_lossy().replace('\\', "/"))
}

pub fn safe_relative_output(workspace: &Path, raw: &str) -> Result<PathBuf, RouteError> {
    safe_relative_file(workspace, raw, &["mp4"])
}

pub fn safe_relative_file(
    workspace: &Path,
    raw: &str,
    extensions: &[&str],
) -> Result<PathBuf, RouteError> {
    let relative = relative_output_path(raw)?;
    let extension = relative
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !extensions.iter().any(|allowed| *allowed == extension) {
        return Err(bad_request(
            "invalid_output",
            format!("output path must end with .{}", extensions.join(", .")),
        ));
    }
    finalize_output_path(workspace, &relative)
}

fn relative_output_path(raw: &str) -> Result<PathBuf, RouteError> {
    if raw.trim().is_empty() || raw.contains('\0') || raw.contains("://") || raw.starts_with('-') {
        return Err(bad_request("invalid_output", "output path is malformed"));
    }
    let candidate = Path::new(raw);
    if candidate.is_absolute() {
        return Err(bad_request(
            "invalid_output",
            "output path must be relative to the workspace",
        ));
    }
    let mut relative = PathBuf::new();
    for component in candidate.components() {
        match component {
            Component::Normal(part) => relative.push(part),
            _ => {
                return Err(bad_request(
                    "invalid_output",
                    "output path must not contain traversal components",
                ));
            }
        }
    }
    Ok(relative)
}

fn finalize_output_path(workspace: &Path, relative: &Path) -> Result<PathBuf, RouteError> {
    let root = workspace_root(workspace)?;
    let target = root.join(relative);
    let Some(parent) = target.parent() else {
        return Ok(target);
    };
    std::fs::create_dir_all(parent).map_err(|err| {
        error(
            500,
            "output_dir_failed",
            format!("cannot create output directory: {err}"),
        )
    })?;
    let canonical_parent = std::fs::canonicalize(parent).map_err(|err| {
        error(
            500,
            "output_dir_failed",
            format!("cannot resolve output directory: {err}"),
        )
    })?;
    if !canonical_parent.starts_with(&root) {
        return Err(error(
            400,
            "path_outside_workspace",
            "output directory resolves outside the workspace",
        ));
    }
    Ok(target
        .file_name()
        .map(|name| canonical_parent.join(name))
        .unwrap_or(target))
}
