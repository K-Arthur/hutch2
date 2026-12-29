//! ACP permission payload adapter.
//!
//! The adapter owns the translation from ZeroClaw's ACP permission envelope to
//! a structured `Action`. Structured `rawInput` fields (`command`, `url`,
//! `path`, `method`, recipients) are authoritative; ZeroClaw's human-readable
//! content summary is parsed once into the same known fields only when the
//! structured values are absent.

use hutch_policy::{Action, ActionClass, Attachment, Target, TargetKind};

use crate::json::Json;

use super::permission_identity;
use super::summary::SummaryFields;

const SUMMARY_LIMIT: usize = 80;

#[derive(Clone, Debug)]
pub struct AcpPermission {
    pub session_id: Option<String>,
    pub source_approval_id: String,
    pub tool: String,
    pub summary: String,
    pub summary_truncated: bool,
    pub option_ids: Vec<String>,
    pub option_kinds: Vec<String>,
    pub raw_input: Json,
}

pub fn parse_permission(params: &Json) -> Result<AcpPermission, String> {
    let session_id = params
        .get("sessionId")
        .and_then(Json::as_str)
        .map(str::to_string);
    let tool_call = params
        .get("toolCall")
        .ok_or_else(|| "permission request has no toolCall".to_string())?;
    let source_approval_id = tool_call
        .get("toolCallId")
        .and_then(Json::as_str)
        .ok_or_else(|| "permission request has no toolCallId".to_string())?
        .to_string();
    let raw_input = tool_call
        .get("rawInput")
        .cloned()
        .unwrap_or_else(|| Json::Object(Vec::new()));
    if !matches!(raw_input, Json::Object(_)) {
        return Err("permission request rawInput must be an object".to_string());
    }
    let tool = permission_identity::resolve_tool(params, tool_call, &raw_input)?;
    let summary = summary_text(tool_call);
    permission_identity::validate_context(&tool, &raw_input, &SummaryFields::parse(&summary))?;
    let summary_truncated =
        summary.len() >= SUMMARY_LIMIT || summary.ends_with('…') || summary.ends_with("...");
    let (option_ids, option_kinds) = options(params)?;
    Ok(AcpPermission {
        session_id,
        source_approval_id,
        tool,
        summary,
        summary_truncated,
        option_ids,
        option_kinds,
        raw_input,
    })
}

fn summary_text(tool_call: &Json) -> String {
    let Some(items) = tool_call.get("content").and_then(Json::as_array) else {
        return String::new();
    };
    let parts = items
        .iter()
        .filter_map(|item| {
            item.get("content")
                .and_then(|content| content.get("text"))
                .and_then(Json::as_str)
                .or_else(|| item.get("text").and_then(Json::as_str))
        })
        .collect::<Vec<_>>();
    parts.join("\n")
}

fn options(params: &Json) -> Result<(Vec<String>, Vec<String>), String> {
    let items = params
        .get("options")
        .and_then(Json::as_array)
        .ok_or_else(|| "permission request has no options".to_string())?;
    let mut ids = Vec::new();
    let mut kinds = Vec::new();
    for item in items {
        let id = item
            .get("optionId")
            .and_then(Json::as_str)
            .ok_or_else(|| "permission option has no optionId".to_string())?;
        let kind = item.get("kind").and_then(Json::as_str).unwrap_or("unknown");
        ids.push(id.to_string());
        kinds.push(kind.to_string());
    }
    Ok((ids, kinds))
}

pub fn action_from_permission(permission: &AcpPermission, prompt: &str) -> Action {
    let summary = SummaryFields::parse(&permission.summary);
    let spec = classify(permission, &summary);
    Action {
        class: spec.class,
        tool: permission.tool.clone(),
        target: Target {
            kind: spec.kind,
            value: spec.value,
            display: Some(permission.summary.clone()),
        },
        intent: prompt.to_string(),
        content_summary: Some(permission.summary.clone()),
        recipients: spec.recipients,
        attachments: Vec::<Attachment>::new(),
        amount: None,
        reversible: matches!(
            spec.class,
            ActionClass::Read | ActionClass::Write | ActionClass::Network
        ),
    }
}

struct ActionSpec {
    class: ActionClass,
    kind: TargetKind,
    value: String,
    recipients: Vec<String>,
}

fn classify(permission: &AcpPermission, summary: &SummaryFields) -> ActionSpec {
    let raw = &permission.raw_input;
    let (class, kind, value) = match permission.tool.as_str() {
        "http_request" => http_action(raw, summary),
        "shell" => shell_action(raw, summary),
        "read_file" | "list_dir" | "glob" | "grep" => path_action(raw, summary, ActionClass::Read),
        "write_file" | "edit_file" | "create_file" | "file_write" | "file_edit" => {
            path_action(raw, summary, ActionClass::Write)
        }
        "web_fetch" | "fetch" => (
            ActionClass::Network,
            TargetKind::Url,
            target_value(raw, summary, "url", &permission.summary),
        ),
        _ => (
            ActionClass::Other,
            TargetKind::Other,
            permission.summary.clone(),
        ),
    };
    ActionSpec {
        recipients: if class == ActionClass::Send {
            recipient_values(raw, summary)
        } else {
            Vec::new()
        },
        class,
        kind,
        value,
    }
}

fn http_action(raw: &Json, summary: &SummaryFields) -> (ActionClass, TargetKind, String) {
    let method = field(raw, summary, "method", "").unwrap_or_default();
    let class = if matches!(
        method
            .split(',')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase()
            .as_str(),
        "POST" | "PUT" | "PATCH"
    ) {
        ActionClass::Send
    } else {
        ActionClass::Network
    };
    let target = field(raw, summary, "url", "").unwrap_or_else(|| summary.raw.clone());
    (class, TargetKind::Url, target)
}

fn shell_action(raw: &Json, summary: &SummaryFields) -> (ActionClass, TargetKind, String) {
    let command = field(raw, summary, "command", "").unwrap_or_else(|| summary.raw.clone());
    let class = if command.split_whitespace().next() == Some("rm") {
        ActionClass::Delete
    } else {
        ActionClass::Execute
    };
    (class, TargetKind::Command, command)
}

fn path_action(
    raw: &Json,
    summary: &SummaryFields,
    class: ActionClass,
) -> (ActionClass, TargetKind, String) {
    let target = field(raw, summary, "path", "").unwrap_or_else(|| summary.raw.clone());
    (class, TargetKind::Path, target)
}

fn target_value(raw: &Json, summary: &SummaryFields, key: &str, fallback: &str) -> String {
    field(raw, summary, key, fallback).unwrap_or_else(|| fallback.to_string())
}

fn field(raw: &Json, summary: &SummaryFields, key: &str, fallback: &str) -> Option<String> {
    raw_string(raw, key)
        .or_else(|| summary.get(key).map(str::to_string))
        .or_else(|| (!fallback.is_empty()).then(|| fallback.to_string()))
}

fn raw_string(raw: &Json, key: &str) -> Option<String> {
    raw.get(key)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn recipient_values(raw: &Json, summary: &SummaryFields) -> Vec<String> {
    for key in ["to", "recipient"] {
        if let Some(value) = raw.get(key) {
            if let Some(text) = value.as_str() {
                return split_recipients(text);
            }
            if let Some(items) = value.as_array() {
                return items
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
                    .collect();
            }
        }
    }
    for key in ["to", "recipient"] {
        if let Some(text) = summary.get(key) {
            return split_recipients(text);
        }
    }
    Vec::new()
}

fn split_recipients(text: &str) -> Vec<String> {
    text.split([',', ';'])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}
