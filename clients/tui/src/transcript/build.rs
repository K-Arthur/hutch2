mod builder;

use serde_json::Value;

use super::{Item, is_terminal_state};
use crate::model::ToolCallJoin;

pub(crate) use builder::Builder;

pub(super) fn build_timeline(
    prompt: &str,
    records: &[Value],
    tool_calls: &[ToolCallJoin],
    run_state: &str,
    pending_approval: Option<&str>,
    created_at: &str,
) -> Vec<Item> {
    let terminal = is_terminal_state(run_state);
    let waiting = run_state == "waiting_approval" || (pending_approval.is_some() && !terminal);
    let mut builder = Builder::new(prompt, created_at, terminal, waiting, tool_calls);
    for record in records {
        builder.apply_record(record);
    }
    builder.into_items()
}

pub(super) fn apply_join_state(
    tool: &mut super::ToolView,
    join: &ToolCallJoin,
    waiting: bool,
    terminal: bool,
) {
    if let Some(receipt) = &join.receipt {
        tool.status = if receipt.kind == "denial" {
            super::ToolState::Denied
        } else if receipt.outcome == "failed" {
            super::ToolState::Failed
        } else {
            super::ToolState::Done
        };
    }
    if let Some(approval) = &join.approval {
        match approval.decision.as_deref() {
            None if waiting => {
                tool.status = super::ToolState::Parked;
                tool.approval = Some("waiting on you".to_string());
            }
            Some(decision) => {
                tool.approval = Some(format!("approval: {decision}"));
                if decision == "deny" {
                    tool.status = super::ToolState::Denied;
                }
            }
            _ => {}
        }
    }
    if tool.status == super::ToolState::Proposed && !terminal && !waiting {
        tool.status = super::ToolState::Running;
    }
}

pub(super) fn result_output<'a>(payload: &'a Value, receipt: Option<&'a Value>) -> Option<&'a str> {
    receipt
        .and_then(|receipt| receipt.get("output"))
        .and_then(Value::as_str)
        .or_else(|| {
            payload
                .get("result")
                .and_then(|result| result.get("output"))
                .and_then(Value::as_str)
        })
}

pub(super) fn result_status(receipt: &Value) -> super::ToolState {
    match (
        receipt.get("kind").and_then(Value::as_str),
        receipt.get("outcome").and_then(Value::as_str),
    ) {
        (Some("denial"), _) => super::ToolState::Denied,
        (_, Some("failed")) => super::ToolState::Failed,
        _ => super::ToolState::Done,
    }
}

pub(super) fn is_turn_cancelled(update: &Value) -> bool {
    update.get("name").and_then(Value::as_str) == Some("turn-cancelled")
        && update.get("kind").and_then(Value::as_str) == Some("think")
        && update
            .get("toolCallId")
            .and_then(Value::as_str)
            .is_some_and(|id| id.starts_with("turn-cancelled-"))
}

pub(super) fn record_time(record: &Value) -> Option<String> {
    record
        .get("occurred_at")
        .and_then(Value::as_str)
        .and_then(short_time)
}

pub(super) fn short_time(timestamp: &str) -> Option<String> {
    timestamp.get(11..16).map(str::to_string)
}
