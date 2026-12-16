use crate::json::Json;
use crate::store::payload::{self, Receipt, ToolExecuted, ToolProposed};
use crate::store::{Direction, EventType};
use crate::time::now_rfc3339;

use super::{TraceAction, TraceRecorder, command_target};

#[derive(Clone, Debug)]
pub struct ProposalState {
    pub seq: u64,
    pub tool_call_id: String,
    pub tool_name: String,
    pub raw_input: Json,
    pub occurred_at: String,
    pub merged: bool,
}

pub(super) fn map_tool_call(
    recorder: &mut TraceRecorder,
    seq: u64,
    update: &Json,
    value: Json,
) -> Option<TraceAction> {
    let Some(id) = update.get("toolCallId").and_then(Json::as_str) else {
        recorder.push_unmapped(
            seq,
            value,
            "tool_call without toolCallId: no C3 event type",
            Direction::In,
        );
        return None;
    };
    if is_turn_cancelled(update) {
        recorder.push_unmapped(
            seq,
            value,
            "synthetic turn-cancelled system event (toolCallId prefix + kind=think): treated as a system event, not a tool proposal",
            Direction::In,
        );
        return None;
    }
    if recorder.proposal(id).is_some() {
        recorder.push_unmapped(
            seq,
            value,
            "duplicate tool_call for a known toolCallId; no C3 event type",
            Direction::In,
        );
        return None;
    }
    let name = tool_name(update);
    let raw_input = object_or_empty(update.get("rawInput"));
    let proposal = ProposalState {
        seq,
        tool_call_id: id.to_string(),
        tool_name: name.clone(),
        raw_input: raw_input.clone(),
        occurred_at: now_rfc3339(),
        merged: false,
    };
    recorder.insert_proposal(id.to_string(), proposal);
    recorder.push_pending_tool(seq);
    Some(TraceAction::ToolActivity {
        tool: name,
        raw_input,
    })
}

pub(super) fn map_tool_update(
    recorder: &mut TraceRecorder,
    seq: u64,
    update: &Json,
    value: Json,
) -> Option<TraceAction> {
    let Some(id) = update.get("toolCallId").and_then(Json::as_str) else {
        recorder.push_unmapped(
            seq,
            value,
            "tool_call_update without toolCallId: no C3 event type",
            Direction::In,
        );
        return None;
    };
    let status = update
        .get("status")
        .and_then(Json::as_str)
        .unwrap_or("running")
        .to_ascii_lowercase();
    let incoming = update.get("rawInput");
    let current = recorder.proposal(id).cloned();
    let activity = if let Some(mut proposal) = current {
        if !proposal.merged {
            if let Some(incoming) = incoming.filter(|value| value.as_object().is_some()) {
                proposal.raw_input = merge(proposal.raw_input.clone(), incoming);
            }
            if let Some(name) = update.get("name").and_then(Json::as_str) {
                proposal.tool_name = name.to_string();
            }
            let payload =
                proposed_payload(&proposal, Some("tool_call+tool_call_update"), Some(seq));
            let occurred = proposal.occurred_at.clone();
            let proposal_seq = proposal.seq;
            proposal.merged = true;
            recorder.replace_proposal(id, proposal.clone());
            recorder.push_event(
                proposal_seq,
                EventType::ToolProposed,
                payload,
                occurred,
                Direction::In,
            );
        }
        let activity = (proposal.tool_name.clone(), proposal.raw_input.clone());
        push_update_entry(recorder, seq, update, &status, proposal, value);
        Some(activity)
    } else {
        let raw_input = incoming.cloned();
        let name = update
            .get("name")
            .and_then(Json::as_str)
            .map(str::to_string);
        push_orphan_update(recorder, seq, update, &status, value, id);
        name.zip(raw_input)
    };
    activity.map(|(tool, raw_input)| TraceAction::ToolActivity { tool, raw_input })
}

fn push_update_entry(
    recorder: &mut TraceRecorder,
    seq: u64,
    update: &Json,
    status: &str,
    proposal: ProposalState,
    value: Json,
) {
    if terminal(status) {
        let denied = denial_output(update).is_some();
        let payload = terminal_payload(update, status, &proposal);
        let event_type = if denied {
            EventType::ReceiptStored
        } else {
            EventType::ToolExecuted
        };
        recorder.push_event(seq, event_type, payload, now_rfc3339(), Direction::In);
        return;
    }
    let reason = format!(
        "tool_call_update status={status}: progress/args update; merged into tool.proposed at acp trace seq {}",
        proposal.seq
    );
    recorder.push_unmapped(seq, value, reason, Direction::In);
}

fn push_orphan_update(
    recorder: &mut TraceRecorder,
    seq: u64,
    update: &Json,
    status: &str,
    value: Json,
    id: &str,
) {
    if terminal(status) {
        let proposal = ProposalState {
            seq,
            tool_call_id: id.to_string(),
            tool_name: update
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("tool")
                .to_string(),
            raw_input: object_or_empty(update.get("rawInput")),
            occurred_at: now_rfc3339(),
            merged: true,
        };
        let denied = denial_output(update).is_some();
        let payload = terminal_payload(update, status, &proposal);
        let event_type = if denied {
            EventType::ReceiptStored
        } else {
            EventType::ToolExecuted
        };
        recorder.push_event(seq, event_type, payload, now_rfc3339(), Direction::In);
        return;
    }
    recorder.push_unmapped(
        seq,
        value,
        format!("tool_call_update status={status}: progress update for an unknown tool call"),
        Direction::In,
    );
}

pub(super) fn proposed_payload(
    proposal: &ProposalState,
    args_source: Option<&str>,
    args_source_seq: Option<u64>,
) -> Json {
    let payload = payload::tool_proposed(&ToolProposed {
        tool_call_id: &proposal.tool_call_id,
        tool_name: &proposal.tool_name,
        raw_input: proposal.raw_input.clone(),
        status: "pending",
        approval_id: None,
        proposed_at: &proposal.occurred_at,
    });
    payload::tool_proposed_with_args(payload, args_source, args_source_seq)
}

fn terminal_payload(update: &Json, status: &str, proposal: &ProposalState) -> Json {
    let output = output_text(update);
    let (command, target) = command_target(&proposal.raw_input);
    if let Some(denied_output) = denial_output(update) {
        let receipt = Receipt {
            receipt_id: format!("receipt-{}", proposal.tool_call_id),
            kind: "denial".to_string(),
            tool_call_id: proposal.tool_call_id.clone(),
            approval_id: None,
            outcome: "denied".to_string(),
            command,
            target,
            output: Some(denied_output),
            output_truncated: false,
            recorded_at: now_rfc3339(),
            source_form: "standalone".to_string(),
        };
        return payload::receipt_stored(&receipt);
    }
    let outcome = if status == "failed" {
        "failed"
    } else {
        "executed"
    };
    let tool_status = if status == "failed" {
        "failed"
    } else {
        "completed"
    };
    let receipt = Receipt {
        receipt_id: format!("receipt-{}", proposal.tool_call_id),
        kind: "execution".to_string(),
        tool_call_id: proposal.tool_call_id.clone(),
        approval_id: None,
        outcome: outcome.to_string(),
        command,
        target,
        output: output.clone(),
        output_truncated: false,
        recorded_at: now_rfc3339(),
        source_form: "embedded".to_string(),
    };
    payload::tool_executed(&ToolExecuted {
        tool_call_id: proposal.tool_call_id.clone(),
        tool_name: proposal.tool_name.clone(),
        status: tool_status.to_string(),
        started_at: proposal.occurred_at.clone(),
        ended_at: now_rfc3339(),
        output,
        output_truncated: false,
        receipt,
    })
}

fn denial_output(update: &Json) -> Option<String> {
    let status = update.get("status").and_then(Json::as_str).unwrap_or("");
    if status != "failed" && status != "denied" {
        return None;
    }
    let output = output_text(update)?;
    let lower = output.to_ascii_lowercase();
    if lower.contains("denied by user")
        || lower.contains("permission denied")
        || lower.contains("rejected by user")
    {
        Some(output)
    } else {
        None
    }
}

fn tool_name(update: &Json) -> String {
    update
        .get("name")
        .and_then(Json::as_str)
        .or_else(|| update.get("title").and_then(Json::as_str))
        .unwrap_or("tool")
        .to_string()
}

fn output_text(update: &Json) -> Option<String> {
    if let Some(text) = update.get("rawOutput").and_then(Json::as_str) {
        return Some(text.to_string());
    }
    if let Some(text) = update.get("body").and_then(Json::as_str) {
        return Some(text.to_string());
    }
    let blocks = update.get("content").and_then(Json::as_array)?;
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
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn merge(current: Json, incoming: &Json) -> Json {
    let Some(entries) = incoming.as_object() else {
        return current;
    };
    let Json::Object(mut target) = current else {
        return incoming.clone();
    };
    for (key, value) in entries {
        if let Some(existing) = target.iter_mut().find(|(name, _)| name == key) {
            existing.1 = value.clone();
        } else {
            target.push((key.clone(), value.clone()));
        }
    }
    Json::Object(target)
}

pub(super) fn object_or_empty(value: Option<&Json>) -> Json {
    match value {
        Some(value) if value.as_object().is_some() => value.clone(),
        _ => Json::Object(Vec::new()),
    }
}

fn is_turn_cancelled(update: &Json) -> bool {
    update.get("name").and_then(Json::as_str) == Some("turn-cancelled")
        && update.get("kind").and_then(Json::as_str) == Some("think")
        && update
            .get("toolCallId")
            .and_then(Json::as_str)
            .is_some_and(|id| id.starts_with("turn-cancelled-"))
}

fn terminal(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "denied")
}

pub fn map_stop_reason(reason: &str) -> &'static str {
    match reason {
        "end_turn" => "end_turn",
        "cancelled" => "cancelled",
        "timeout" => "timeout",
        "budget_exhausted" => "budget_exhausted",
        "policy_denied" => "policy_denied",
        _ => "error",
    }
}
