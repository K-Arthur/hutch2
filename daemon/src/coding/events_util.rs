//! Payload helpers for ACP tool updates and message chunks.

use crate::json::Json;
use crate::store::EventType;
use crate::store::payload::{self, Receipt, ToolExecuted};

use super::events::TurnEvents;

pub(super) struct ToolProposal {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) raw_input: Json,
    pub(super) occurred_at: String,
    pub(super) proposed: bool,
    pub(super) executed: bool,
}

const OUTPUT_LIMIT: usize = 64 * 1024;

pub(super) fn emit_executed(
    events: &mut TurnEvents,
    proposal: &mut ToolProposal,
    update: &Json,
    status: &str,
) {
    let output = bounded_output(&output_text(update));
    let (command, target) = command_and_target(&proposal.raw_input);
    let failed = matches!(status, "failed" | "error" | "denied");
    let receipt = Receipt {
        receipt_id: format!("receipt-{}", proposal.id),
        kind: if failed { "denial" } else { "execution" }.to_string(),
        tool_call_id: proposal.id.clone(),
        approval_id: None,
        outcome: if failed { "failed" } else { "executed" }.to_string(),
        command: command.clone(),
        target,
        output: Some(output.clone()),
        output_truncated: output.len() >= OUTPUT_LIMIT,
        recorded_at: crate::time::now_rfc3339(),
        source_form: "embedded".to_string(),
    };
    let payload = payload::tool_executed(&ToolExecuted {
        tool_call_id: proposal.id.clone(),
        tool_name: proposal.name.clone(),
        status: if failed { "failed" } else { "completed" }.to_string(),
        started_at: proposal.occurred_at.clone(),
        ended_at: receipt.recorded_at.clone(),
        output: Some(output),
        output_truncated: receipt.output_truncated,
        receipt,
    });
    events.append_event(
        EventType::ToolExecuted,
        payload,
        &crate::time::now_rfc3339(),
    );
    proposal.executed = true;
}

pub(super) fn infer_tool_name(update: &Json) -> String {
    if let Some(name) = update
        .get("name")
        .and_then(Json::as_str)
        .filter(|value| !value.trim().is_empty())
    {
        return name.to_string();
    }
    let kind = update.get("kind").and_then(Json::as_str).unwrap_or("");
    let title = update.get("title").and_then(Json::as_str).unwrap_or("");
    let raw = update.get("rawInput");
    if raw
        .and_then(|value| value.get("command").or_else(|| value.get("cmd")))
        .is_some()
        || kind == "execute"
        || title.starts_with("Shell")
    {
        return "shell".to_string();
    }
    match kind {
        "edit" => "edit",
        "delete" => "delete",
        "read" | "search" => "read",
        "fetch" => "webfetch",
        _ if title.is_empty() => "tool",
        _ => "tool",
    }
    .to_string()
}

pub(super) fn content_text(update: &Json) -> String {
    update
        .get("content")
        .and_then(|content| content.get("text"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

pub(super) fn output_text(update: &Json) -> String {
    if let Some(text) = update.get("rawOutput").and_then(Json::as_str) {
        return text.to_string();
    }
    let Some(blocks) = update.get("content").and_then(Json::as_array) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for block in blocks {
        if let Some(text) = block
            .get("content")
            .and_then(|content| content.get("text"))
            .and_then(Json::as_str)
            .or_else(|| block.get("text").and_then(Json::as_str))
        {
            parts.push(text.to_string());
        } else if block.get("type").and_then(Json::as_str) == Some("diff") {
            parts.push(block.to_string());
        }
    }
    parts.join("\n")
}

pub(super) fn bounded_output(text: &str) -> String {
    if text.len() <= OUTPUT_LIMIT {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(OUTPUT_LIMIT).collect();
    clipped.push_str("\n… output truncated …");
    clipped
}

pub(super) fn command_and_target(raw: &Json) -> (Option<String>, Option<String>) {
    let command = raw
        .get("command")
        .or_else(|| raw.get("cmd"))
        .and_then(Json::as_str)
        .map(str::to_string);
    let target = command.clone().or_else(|| {
        ["path", "filePath", "file_path", "file", "url"]
            .iter()
            .find_map(|key| raw.get(key).and_then(Json::as_str).map(str::to_string))
    });
    (command, target)
}

pub(super) fn object_or_empty(value: Option<&Json>) -> Json {
    match value {
        Some(value) if value.as_object().is_some() => value.clone(),
        _ => Json::Object(Vec::new()),
    }
}

pub(super) fn has_args(value: &Json) -> bool {
    value.as_object().is_some_and(|entries| !entries.is_empty())
}

pub(super) fn merge(mut current: Json, incoming: &Json) -> Json {
    let Some(entries) = incoming.as_object() else {
        return current;
    };
    let Json::Object(target) = &mut current else {
        return incoming.clone();
    };
    for (key, value) in entries {
        if let Some(existing) = target.iter_mut().find(|(name, _)| name == key) {
            existing.1 = value.clone();
        } else {
            target.push((key.clone(), value.clone()));
        }
    }
    current
}

pub(super) fn terminal(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "denied" | "error")
}

pub(super) fn synthetic_cancelled(update: &Json) -> bool {
    let id = update
        .get("toolCallId")
        .and_then(Json::as_str)
        .unwrap_or("");
    let name = update.get("name").and_then(Json::as_str).unwrap_or("");
    let title = update.get("title").and_then(Json::as_str).unwrap_or("");
    let kind = update.get("kind").and_then(Json::as_str).unwrap_or("");
    id.starts_with("turn-cancelled-")
        || (name == "turn-cancelled" && kind == "think")
        || title == "turn-cancelled"
}
