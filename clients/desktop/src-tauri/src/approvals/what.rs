use serde_json::{Value, json};

use super::records;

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
    let phrase = action_phrase(&class, &tool, &target_value, command.as_deref());
    let missing = phrase.is_empty();
    let text = if missing {
        "Not recorded in the store: the proposal has no action, target or summary.".to_string()
    } else if summary.is_empty() || summary == phrase {
        phrase.clone()
    } else {
        format!("{phrase} — {summary}")
    };
    let title = if missing {
        "Approval requested".to_string()
    } else if phrase.is_empty() {
        format!("Hutch wants to use {tool}")
    } else {
        format!("Hutch wants to {}", lower_first(&phrase))
    };
    let preview = preview_text(command.as_deref(), raw_input.as_ref(), &summary);
    json!({
        "title": title,
        "text": text,
        "phrase": phrase,
        "summary": summary,
        "summary_truncated": summary_truncated,
        "tool": tool,
        "target_kind": target_kind,
        "target_value": target_value,
        "command": command,
        "raw_input": raw_input,
        "prompt": prompt,
        "preview": preview,
        "missing": missing,
        "source": "approval.requested + tool.proposed + run.started",
    })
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

fn preview_text(command: Option<&str>, raw_input: Option<&Value>, summary: &str) -> String {
    if let Some(command) = command {
        return command.to_string();
    }
    if let Some(raw) = raw_input {
        let empty = raw.as_object().is_some_and(|object| object.is_empty());
        if !empty
            && !raw.is_null()
            && let Ok(text) = serde_json::to_string_pretty(raw)
        {
            return text;
        }
    }
    summary.to_string()
}

fn lower_first(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}
