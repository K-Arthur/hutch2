//! Permission tool-name inference and human summary text.

use crate::json::Json;

use super::permission_guard::clip;

pub(super) fn infer_tool(tool_call: &Json, raw: &Json) -> String {
    if let Some(tool) = raw.get("tool").and_then(Json::as_str) {
        return normalize_name(tool);
    }
    if let Some(name) = tool_call.get("name").and_then(Json::as_str) {
        return normalize_name(name);
    }
    let kind = tool_call.get("kind").and_then(Json::as_str).unwrap_or("");
    let title = tool_call.get("title").and_then(Json::as_str).unwrap_or("");
    if raw.get("command").is_some()
        || raw.get("cmd").is_some()
        || kind == "execute"
        || title.starts_with("Shell")
    {
        return "shell".to_string();
    }
    match kind {
        "edit" => "edit".to_string(),
        "delete" => "delete".to_string(),
        "read" | "search" => "read".to_string(),
        "fetch" => "webfetch".to_string(),
        _ if path_field(raw).is_some() => {
            if raw.get("content").is_some()
                || raw.get("newString").is_some()
                || raw.get("new_string").is_some()
            {
                "edit".to_string()
            } else {
                "read".to_string()
            }
        }
        _ => "unknown".to_string(),
    }
}

pub(super) fn normalize_name(value: &str) -> String {
    value.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}

pub(super) fn summary_text(tool_call: &Json, tool: &str, raw: &Json) -> String {
    if let Some(title) = tool_call
        .get("title")
        .and_then(Json::as_str)
        .filter(|value| !value.trim().is_empty())
    {
        return clip(title);
    }
    if let Some(command) = raw
        .get("command")
        .or_else(|| raw.get("cmd"))
        .and_then(Json::as_str)
    {
        return clip(&format!("{tool}: {command}"));
    }
    if let Some(path) = path_field(raw) {
        return clip(&format!("{tool}: {path}"));
    }
    if let Some(url) = raw.get("url").and_then(Json::as_str) {
        return clip(&format!("{tool}: {url}"));
    }
    tool.to_string()
}

pub(super) fn path_field(raw: &Json) -> Option<String> {
    for key in ["path", "filePath", "file_path", "file", "target"] {
        if let Some(value) = raw.get(key).and_then(Json::as_str)
            && !value.trim().is_empty()
        {
            return Some(value.to_string());
        }
    }
    None
}
