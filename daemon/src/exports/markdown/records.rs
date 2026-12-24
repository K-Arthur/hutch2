use crate::json::Json;

use super::render::{
    escape_summary, event_type, fence, join_text, money_text, opt_line, payload, pretty_json, text,
};
use super::structured;

pub fn render(out: &mut String, run: &Json) {
    let events = run.get("events").and_then(Json::as_array).unwrap_or(&[]);
    let mut covered = vec![false; events.len()];
    for (index, event) in events.iter().enumerate() {
        covered[index] = matches!(
            event_type(event),
            "run.started" | "run.ended" | "persistent.step" | "budget.tick"
        );
    }
    let mut other = Vec::new();
    for index in 0..events.len() {
        if covered[index] {
            continue;
        }
        let event = &events[index];
        covered[index] = true;
        match event_type(event) {
            "tool.proposed" => write_tool_group(out, events, &mut covered, index),
            "tool.executed" => write_tool_event(out, event),
            "receipt.stored" => write_receipt_payload(out, payload(event)),
            "approval.requested" => write_approval_group(out, events, &mut covered, index),
            "approval.decided" | "approval.expired" | "approval.withdrawn" => {
                write_approval_outcome(out, event);
            }
            "policy.decision" => structured::policy(out, event),
            "routing.decision" => structured::routing_decision(out, event),
            "routing.fallback" => structured::routing_fallback(out, event),
            "routing.fallback_served" => structured::routing_served(out, event),
            "cache.measurement" => structured::cache(out, event),
            "context.condense" => structured::context(out, event),
            "standing_rule" => structured::standing_rule(out, event),
            "verification.check" => structured::verification(out, event),
            _ => other.push(index),
        }
    }
    structured::budget_table(out, events);
    if !other.is_empty() {
        out.push_str("\n### Other records\n\n");
        for index in other {
            write_other(out, &events[index]);
        }
    }
    write_unmapped(out, run);
}

fn write_tool_group(out: &mut String, events: &[Json], covered: &mut [bool], proposed: usize) {
    let value = payload(&events[proposed]);
    let call_id = text(value, "tool_call_id");
    let mut executed = None;
    let mut stored = None;
    for (index, candidate) in events.iter().enumerate() {
        if index == proposed || covered[index] {
            continue;
        }
        match event_type(candidate) {
            "tool.executed"
                if executed.is_none() && text(payload(candidate), "tool_call_id") == call_id =>
            {
                covered[index] = true;
                executed = Some(index);
            }
            "receipt.stored" if stored.is_none() => {
                let receipt = payload(candidate).get("receipt").unwrap_or(&Json::Null);
                if text(receipt, "tool_call_id") == call_id {
                    covered[index] = true;
                    stored = Some(index);
                }
            }
            _ => {}
        }
    }
    let executed_payload = executed.map(|index| payload(&events[index]));
    let stored_payload = stored.map(|index| payload(&events[index]));
    let receipt = executed_payload
        .and_then(|value| value.get("receipt"))
        .filter(|value| !matches!(value, Json::Null))
        .or_else(|| {
            stored_payload
                .and_then(|value| value.get("receipt"))
                .filter(|value| !matches!(value, Json::Null))
        });
    let status = executed_payload
        .map(|value| text(value, "status"))
        .filter(|value| !value.is_empty())
        .or_else(|| receipt.map(|value| text(value, "outcome")))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| text(value, "status"));
    let result = executed_payload.and_then(|value| value.get("result"));
    write_tool_block(out, value, status, receipt, result);
    if executed_payload.is_some()
        && let Some(stored) = stored_payload
    {
        write_receipt_payload(out, stored);
    }
}

fn write_tool_event(out: &mut String, event: &Json) {
    let value = payload(event);
    let receipt = value
        .get("receipt")
        .filter(|item| !matches!(item, Json::Null));
    write_tool_block(
        out,
        value,
        text(value, "status"),
        receipt,
        value.get("result"),
    );
}

fn write_tool_block(
    out: &mut String,
    proposed: &Json,
    status: &str,
    receipt: Option<&Json>,
    result: Option<&Json>,
) {
    let name = text(proposed, "tool_name");
    let summary = escape_summary(&format!("Tool: {name} — {status}"));
    out.push_str(&format!("\n<details>\n<summary>{summary}</summary>\n\n"));
    let input = proposed
        .get("raw_input")
        .filter(|value| !matches!(value, Json::Null));
    if let Some(input) = input {
        out.push_str("**Input**\n\n");
        out.push_str(&fence(&pretty_json(input), "json"));
        out.push('\n');
    }
    let (command, target) = tool_command_target(input, receipt);
    opt_line(out, "Command", &command);
    opt_line(out, "Target", &target);
    if let Some(receipt) = receipt {
        let kind = text(receipt, "kind");
        let outcome = text(receipt, "outcome");
        opt_line(out, "Receipt", &format!("{kind} — {outcome}"));
        opt_line(out, "Approval", text(receipt, "approval_id"));
    }
    opt_line(out, "Approval", text(proposed, "approval_id"));
    let (output, truncated) = tool_output(result, receipt);
    if let Some(output) = output.filter(|value| !value.is_empty()) {
        out.push_str("\n**Output**\n\n");
        out.push_str(&fence(&output, "text"));
        out.push('\n');
    }
    if truncated {
        out.push_str("\n_(truncated in record)_\n");
    }
    out.push_str("</details>\n");
}

fn tool_command_target(input: Option<&Json>, receipt: Option<&Json>) -> (String, String) {
    let command = receipt
        .map(|value| text(value, "command"))
        .filter(|value| !value.is_empty())
        .or_else(|| {
            input
                .and_then(|value| value.get("command"))
                .and_then(Json::as_str)
        })
        .unwrap_or("")
        .to_string();
    let target = receipt
        .map(|value| text(value, "target"))
        .filter(|value| !value.is_empty())
        .or_else(|| {
            input
                .and_then(|value| value.get("target"))
                .and_then(Json::as_str)
        })
        .or_else(|| {
            input
                .and_then(|value| value.get("path"))
                .and_then(Json::as_str)
        })
        .or_else(|| {
            input
                .and_then(|value| value.get("url"))
                .and_then(Json::as_str)
        })
        .unwrap_or("")
        .to_string();
    (command, target)
}

fn tool_output(result: Option<&Json>, receipt: Option<&Json>) -> (Option<String>, bool) {
    let mut truncated = receipt
        .and_then(|value| value.get("output_truncated"))
        .and_then(Json::as_bool)
        .unwrap_or(false);
    if let Some(result) = result.filter(|value| !matches!(value, Json::Null)) {
        truncated |= result
            .get("truncated")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        if let Some(output) = result.get("output") {
            let text_value = match output {
                Json::String(value) => value.clone(),
                other => pretty_json(other),
            };
            return (Some(text_value), truncated);
        }
        let empty = matches!(result, Json::Object(entries) if entries.is_empty())
            || matches!(result, Json::Array(items) if items.is_empty());
        if !empty {
            return (Some(pretty_json(result)), truncated);
        }
    }
    let output = receipt
        .and_then(|value| value.get("output"))
        .and_then(Json::as_str)
        .map(str::to_string);
    (output, truncated)
}

fn write_receipt_payload(out: &mut String, payload: &Json) {
    let receipt = payload.get("receipt").unwrap_or(&Json::Null);
    let kind = text(receipt, "kind");
    let outcome = text(receipt, "outcome");
    let summary = escape_summary(&format!("Receipt: {kind} — {outcome}"));
    out.push_str(&format!("\n<details>\n<summary>{summary}</summary>\n\n"));
    opt_line(out, "Approval", text(receipt, "approval_id"));
    opt_line(out, "Command", text(receipt, "command"));
    opt_line(out, "Target", text(receipt, "target"));
    let output = text(receipt, "output");
    if !output.is_empty() {
        out.push_str("\n**Output**\n\n");
        out.push_str(&fence(output, "text"));
        out.push('\n');
    }
    if receipt
        .get("output_truncated")
        .and_then(Json::as_bool)
        .unwrap_or(false)
    {
        out.push_str("\n_(truncated in record)_\n");
    }
    out.push_str("</details>\n");
}

fn write_approval_group(out: &mut String, events: &[Json], covered: &mut [bool], requested: usize) {
    let value = payload(&events[requested]);
    let approval_id = text(value, "approval_id");
    let mut outcome = None;
    for (index, candidate) in events.iter().enumerate() {
        if index == requested || covered[index] {
            continue;
        }
        let matches_kind = matches!(
            event_type(candidate),
            "approval.decided" | "approval.expired" | "approval.withdrawn"
        );
        if matches_kind && text(payload(candidate), "approval_id") == approval_id {
            covered[index] = true;
            outcome = Some(payload(candidate));
            break;
        }
    }
    let decision = outcome
        .map(approval_decision)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "pending".to_string());
    let action = action_text(value);
    let target = target_text(value);
    let summary = escape_summary(&format!("Approval: {action} — {target} ({decision})"));
    out.push_str(&format!("\n<details>\n<summary>{summary}</summary>\n\n"));
    opt_line(out, "Approval", approval_id);
    opt_line(out, "Target", &target);
    let command = text(value, "command");
    if !command.is_empty() {
        out.push_str("\n**Command**\n\n");
        out.push_str(&fence(command, "text"));
        out.push('\n');
    }
    let mut summary_text = text(value, "summary").to_string();
    if value
        .get("summary_truncated")
        .and_then(Json::as_bool)
        .unwrap_or(false)
    {
        summary_text.push_str(" _(truncated in record)_");
    }
    opt_line(out, "Summary", &summary_text);
    opt_line(out, "Cost so far", &money_text(value.get("cost_so_far")));
    opt_line(out, "Options", &join_text(value, "options"));
    opt_line(out, "Expires", text(value, "expires_at"));
    opt_line(out, "Policy reason", text(value, "policy_reason"));
    opt_line(out, "Decision id", text(value, "decision_id"));
    if let Some(outcome) = outcome {
        approval_outcome_lines(out, outcome);
    }
    out.push_str("</details>\n");
}

fn write_approval_outcome(out: &mut String, event: &Json) {
    let value = payload(event);
    let approval_id = text(value, "approval_id");
    let decision = approval_decision(value);
    let summary = escape_summary(&format!("Approval: {approval_id} ({decision})"));
    out.push_str(&format!("\n<details>\n<summary>{summary}</summary>\n\n"));
    approval_outcome_lines(out, value);
    out.push_str("</details>\n");
}

fn approval_decision(value: &Json) -> String {
    let decided = text(value, "decision");
    if !decided.is_empty() {
        return decided.to_string();
    }
    let state = text(value, "state");
    if !state.is_empty() {
        return state.to_string();
    }
    "pending".to_string()
}

fn approval_outcome_lines(out: &mut String, value: &Json) {
    opt_line(out, "Decision", text(value, "decision"));
    opt_line(out, "Option", text(value, "option_id"));
    opt_line(out, "Decided by", text(value, "decided_by"));
    opt_line(out, "Decided at", text(value, "decided_at"));
    opt_line(out, "Standing rule", text(value, "standing_rule_id"));
    opt_line(out, "Reason", text(value, "reason"));
}

fn action_text(payload: &Json) -> String {
    let action = payload.get("action").unwrap_or(&Json::Null);
    let class = text(action, "class");
    let tool = text(action, "tool");
    match (class.is_empty(), tool.is_empty()) {
        (true, true) => "action".to_string(),
        (true, false) => tool.to_string(),
        (false, true) => class.to_string(),
        (false, false) => format!("{class}/{tool}"),
    }
}

fn target_text(payload: &Json) -> String {
    let target = payload.get("target").unwrap_or(&Json::Null);
    let kind = text(target, "kind");
    let value = text(target, "value");
    match (kind.is_empty(), value.is_empty()) {
        (true, true) => "target".to_string(),
        (true, false) => value.to_string(),
        (false, true) => kind.to_string(),
        (false, false) => format!("{kind}:{value}"),
    }
}

fn write_other(out: &mut String, event: &Json) {
    let kind = event_type(event);
    let run_seq = event
        .get("run_seq")
        .map(|value| value.to_string())
        .unwrap_or_else(|| "0".to_string());
    let store_seq = event
        .get("store_seq")
        .map(|value| value.to_string())
        .unwrap_or_else(|| "0".to_string());
    let summary = escape_summary(&format!(
        "{kind} — run_seq {run_seq} · store_seq {store_seq}"
    ));
    out.push_str(&format!("<details>\n<summary>{summary}</summary>\n\n"));
    out.push_str(&fence(&pretty_json(event), "json"));
    out.push_str("</details>\n\n");
}

fn write_unmapped(out: &mut String, run: &Json) {
    let Some(entries) = run.get("unmapped").and_then(Json::as_array) else {
        return;
    };
    if entries.is_empty() {
        return;
    }
    out.push_str("\n### Unmapped records\n\n");
    for entry in entries {
        let source = text(entry, "source");
        let reason = text(entry, "reason");
        let seq = entry
            .get("seq")
            .map(|value| value.to_string())
            .unwrap_or_else(|| "0".to_string());
        let summary = escape_summary(&format!("{source} — {reason} (seq {seq})"));
        out.push_str(&format!("<details>\n<summary>{summary}</summary>\n\n"));
        let raw = entry.get("raw").unwrap_or(&Json::Null);
        out.push_str(&fence(&pretty_json(raw), "json"));
        out.push_str("</details>\n\n");
    }
}
