//! Tool identity resolution for ACP permission requests.
//!
//! ZeroClaw's `session/request_permission` payload is not uniform across
//! tools: `file_write` and `file_edit` carry structured arguments without a
//! `tool` key, while newer agents may send `toolCall.name` or
//! `_meta.zeroclaw.toolName`. Resolution is explicit and fails closed when the
//! identity is missing, malformed or contradictory.

use crate::json::Json;

use super::summary::SummaryFields;

const FILE_TOOLS: &[&str] = &[
    "file_write",
    "file_edit",
    "write_file",
    "edit_file",
    "create_file",
];

pub(super) fn resolve_tool(
    params: &Json,
    tool_call: &Json,
    raw_input: &Json,
) -> Result<String, String> {
    let mut explicit = Vec::new();
    for value in [
        raw_string(raw_input, "tool"),
        raw_string(tool_call, "name"),
        meta_tool_name(tool_call),
        meta_tool_name(params),
    ]
    .into_iter()
    .flatten()
    {
        explicit.push(value?);
    }
    explicit.sort();
    explicit.dedup();
    match explicit.len() {
        0 => infer_file_tool(raw_input),
        1 => Ok(explicit.remove(0)),
        _ => Err(format!(
            "permission request has conflicting tool identities: {}",
            explicit.join(", ")
        )),
    }
}

fn raw_string(value: &Json, key: &str) -> Option<Result<String, String>> {
    let field = value.get(key)?;
    match field {
        Json::Null => None,
        Json::String(text) if !text.trim().is_empty() => Some(Ok(text.trim().to_string())),
        _ => Some(Err(format!(
            "permission request has a malformed tool identity in {key}"
        ))),
    }
}

fn meta_tool_name(value: &Json) -> Option<Result<String, String>> {
    let zeroclaw = value.get("_meta")?.get("zeroclaw")?;
    raw_string(zeroclaw, "toolName").or_else(|| raw_string(zeroclaw, "tool_name"))
}

fn infer_file_tool(raw_input: &Json) -> Result<String, String> {
    let path = raw_input.get("path").map(|value| match value {
        Json::String(text) if !text.trim().is_empty() => Ok(()),
        _ => Err("permission request has a malformed path".to_string()),
    });
    match path {
        Some(Err(error)) => return Err(error),
        Some(Ok(())) => {}
        None => return Err("permission request has no tool identity".to_string()),
    }
    let has_old = raw_input.get("oldText").is_some();
    let has_new = raw_input.get("newText").is_some();
    if has_old && has_new {
        return validate_text_fields(raw_input, "file_edit");
    }
    if has_new && !has_old {
        return validate_text_fields(raw_input, "file_write");
    }
    Err("permission request has no tool identity".to_string())
}

fn validate_text_fields(raw_input: &Json, tool: &str) -> Result<String, String> {
    for key in ["oldText", "newText"] {
        if let Some(value) = raw_input.get(key)
            && value.as_str().is_none()
        {
            return Err(format!("permission request has a malformed {tool} {key}"));
        }
    }
    Ok(tool.to_string())
}

pub(super) fn validate_context(
    tool: &str,
    raw_input: &Json,
    summary: &SummaryFields,
) -> Result<(), String> {
    if !FILE_TOOLS.contains(&tool) {
        return Ok(());
    }
    let raw_path = raw_string(raw_input, "path").transpose()?;
    let has_path = raw_path.is_some() || summary.get("path").is_some();
    if !has_path {
        return Err(format!("permission request for {tool} has no path"));
    }
    Ok(())
}
