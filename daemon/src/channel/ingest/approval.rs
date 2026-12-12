use crate::json::Json;
use crate::store::payload::{self, ApprovalRequested};
use crate::store::{EventType, RecordDraft};
use crate::time::{add_seconds, now_rfc3339};

use super::tools::{summary_text, tool_name};
use super::{ApprovalInfo, Ingest, RunBuffer};

pub(super) fn approval(
    ingest: &Ingest,
    run: &mut RunBuffer,
    message: &Json,
    params: &Json,
) -> Option<String> {
    let tool_call = params.get("toolCall")?;
    let request_id = scalar(message.get("id"))
        .unwrap_or_else(|| format!("request-{}", crate::time::unix_millis()));
    let source_id = tool_call
        .get("toolCallId")
        .and_then(Json::as_str)
        .unwrap_or(&request_id);
    let tool = tool_name(tool_call);
    let summary = summary_text(tool_call);
    let (target_kind, target_value, command) = target(&tool, &summary);
    let options = options(params.get("options"));
    let now = now_rfc3339();
    let expires_at = add_seconds(&now, 3_600).unwrap_or_else(|| now.clone());
    let approval_id = format!("approval-{request_id}");
    let payload = payload::approval_requested(&ApprovalRequested {
        approval_id: &approval_id,
        source_approval_id: source_id,
        correlated_tool_call_id: None,
        action_class: class(&tool),
        action_tool: &tool,
        target_kind,
        target_value: &target_value,
        command: command.as_deref(),
        summary: &summary,
        summary_truncated: summary.chars().count() >= 80,
        cost_so_far: ingest.cost_so_far(&run.run_id),
        options: options.iter().map(String::as_str).collect(),
        expires_at: &expires_at,
    });
    let draft = RecordDraft::new(
        EventType::ApprovalRequested,
        &run.run_id,
        &now,
        ingest.source(),
        payload,
    )
    .with_session(&run.session_id);
    if let Err(error) = ingest.append(draft) {
        eprintln!("hutch channel ingest: cannot store approval.requested: {error}");
        return None;
    }
    run.approvals.push(ApprovalInfo {
        approval_id,
        tool,
        consumed: false,
    });
    Some(run.run_id.clone())
}

fn target(tool: &str, summary: &str) -> (&'static str, String, Option<String>) {
    if let Some(command) = after(summary, "command: ") {
        return ("command", command.clone(), Some(command));
    }
    if let Some(url) = after(summary, "url: ") {
        return ("url", url.clone(), Some(url));
    }
    if tool == "shell" {
        return ("command", summary.to_string(), Some(summary.to_string()));
    }
    if tool == "http_request" {
        return ("url", summary.to_string(), None);
    }
    ("other", summary.to_string(), None)
}

fn after(text: &str, prefix: &str) -> Option<String> {
    let index = text.find(prefix)? + prefix.len();
    let value = text[index..].trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn class(tool: &str) -> &'static str {
    match tool {
        "shell" => "execute",
        "http_request" => "network",
        "read" | "write" | "edit" => "files",
        _ => "other",
    }
}

fn options(value: Option<&Json>) -> Vec<String> {
    let mut mapped: Vec<String> = Vec::new();
    if let Some(items) = value.and_then(Json::as_array) {
        for item in items {
            let Some(id) = item.get("optionId").and_then(Json::as_str) else {
                continue;
            };
            let decision = match id {
                "allow-once" => "approve_once",
                "allow-always" => "approve_class",
                "reject-once" => "deny",
                other => other,
            };
            if !mapped.iter().any(|item| item.as_str() == decision) {
                mapped.push(decision.to_string());
            }
        }
    }
    if mapped.is_empty() {
        mapped = vec![
            "approve_once".to_string(),
            "approve_class".to_string(),
            "deny".to_string(),
        ];
    }
    mapped
}

fn scalar(value: Option<&Json>) -> Option<String> {
    match value {
        Some(Json::String(text)) => Some(text.clone()),
        Some(Json::Int(number)) => Some(number.to_string()),
        _ => None,
    }
}
