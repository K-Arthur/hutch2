use serde_json::{Value, json};

use super::presentation;
use super::records;
use super::redact;

pub struct Proposal<'a> {
    pub request_payload: &'a Value,
    pub tool_proposed: Option<&'a Value>,
    pub run_started: Option<&'a Value>,
}

pub fn build(proposal: &Proposal<'_>) -> Value {
    let payload = proposal.request_payload;
    let class = records::nested_text(payload, "action", "class").unwrap_or_default();
    let tool = records::nested_text(payload, "action", "tool").unwrap_or_default();
    let target_kind = records::nested_text(payload, "target", "kind").unwrap_or_default();
    let target_value = records::nested_text(payload, "target", "value").unwrap_or_default();
    let command = records::text(payload, "command");
    let summary = records::text_or(payload, "summary");
    let summary_truncated = payload
        .get("summary_truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let raw_input = proposal
        .tool_proposed
        .and_then(|event| event.get("payload"))
        .and_then(|payload| payload.get("raw_input"))
        .cloned();
    let prompt = proposal
        .run_started
        .and_then(|event| event.get("payload"))
        .and_then(|payload| payload.get("prompt"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let phrase = redact::redact_text(&action_phrase(
        &class,
        &tool,
        &target_value,
        command.as_deref(),
    ))
    .text;
    let missing = phrase.is_empty();
    let summary_redaction = redact::redact_text(&summary);
    let safe_summary = summary_redaction.text;
    let (text, title) = summary_and_title(&tool, &phrase, &safe_summary, missing);
    let preview = preview_text(command.as_deref(), raw_input.as_ref(), &summary);
    let target_redaction = redact::redact_text(&target_value);
    let safe_target = target_redaction.text;
    let hidden = preview
        .hidden
        .max(summary_redaction.hidden + target_redaction.hidden);
    json!({
        "title": title,
        "text": text,
        "phrase": phrase,
        "summary": safe_summary,
        "summary_truncated": summary_truncated,
        "tool": tool,
        "target_kind": target_kind,
        "target_value": safe_target,
        "command": command.as_ref().map(|value| redact::redact_text(value).text),
        "raw_input": raw_input.as_ref().map(|value| redact::redact_json(value).0),
        "prompt": prompt.map(|value| redact::redact_text(&value).text),
        "preview": preview.text,
        "preview_full": preview.full,
        "preview_more_chars": preview.more,
        "sensitive": presentation::sensitive_json(hidden),
        "missing": missing,
        "source": "approval.requested + tool.proposed + run.started",
    })
}

fn summary_and_title(
    tool: &str,
    phrase: &str,
    safe_summary: &str,
    missing: bool,
) -> (String, String) {
    let text = if missing {
        "Not recorded in the store: the proposal has no action, target or summary.".to_string()
    } else if safe_summary.is_empty() || safe_summary == phrase {
        phrase.to_string()
    } else {
        format!("{phrase} — {safe_summary}")
    };
    let title = if missing {
        "Approval requested".to_string()
    } else if phrase.is_empty() {
        format!("Hutch wants to use {tool}")
    } else {
        format!("Hutch wants to {}", lower_first(phrase))
    };
    (text, title)
}

fn action_phrase(class: &str, tool: &str, target: &str, command: Option<&str>) -> String {
    let subject = if !target.is_empty() {
        target
    } else {
        command.unwrap_or_default()
    };
    if class.is_empty() && subject.is_empty() {
        return String::new();
    }
    match class {
        "delete" => format!("Delete {subject}"),
        "execute" => format!("Run {subject}"),
        "write" => format!("Write {subject}"),
        "read" => format!("Read {subject}"),
        "send" => format!("Send to {subject}"),
        "network" => format!("Make a network request to {subject}"),
        "pay" => format!("Pay {subject}"),
        "sign" => format!("Sign {subject}"),
        "install" => format!("Install {subject}"),
        "configure" => format!("Change configuration at {subject}"),
        "other" if !tool.is_empty() => format!("Use {tool} on {subject}"),
        "" if !tool.is_empty() => format!("Use {tool} on {subject}"),
        other => format!("Run {other} on {subject}"),
    }
    .trim()
    .to_string()
}

struct Preview {
    text: String,
    full: String,
    more: usize,
    hidden: usize,
}

fn preview_text(command: Option<&str>, raw_input: Option<&Value>, summary: &str) -> Preview {
    let (full, hidden) = if let Some(command) = command {
        let redacted = redact::redact_text(command);
        (redacted.text, redacted.hidden)
    } else if let Some(raw) = raw_input.filter(|value| !empty_input(value)) {
        let (cleaned, hidden) = redact::redact_json(raw);
        let text = serde_json::to_string_pretty(&cleaned).unwrap_or_else(|_| cleaned.to_string());
        (text, hidden)
    } else {
        let redacted = redact::redact_text(summary);
        (redacted.text, redacted.hidden)
    };
    let (text, _, more) = presentation::command_overview(&full, 260);
    Preview {
        text: text.clone(),
        full,
        more,
        hidden,
    }
}

fn empty_input(value: &Value) -> bool {
    value.is_null() || value.as_object().is_some_and(|object| object.is_empty())
}

fn lower_first(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}
