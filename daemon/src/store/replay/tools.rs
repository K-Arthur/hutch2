use crate::json::Json;
use crate::store::payload::{self, Receipt};
use crate::store::record::EventType;
use crate::store::{Store, StoreError};

use super::ReplayState;
use super::helpers::{append, command_from_input, data, string, ts};

pub(super) fn tool_proposed(
    state: &mut ReplayState,
    store: &Store,
    record: &Json,
) -> Result<(), StoreError> {
    let data = data(record)?;
    let tool_call_id = string(data, "tool_call_id")?.to_string();
    let tool = string(data, "tool")?.to_string();
    let approval_id = state.next_approval(&tool);
    let raw_input = data
        .get("args")
        .cloned()
        .unwrap_or(Json::Object(Vec::new()));
    let input = payload::ToolProposed {
        tool_call_id: &tool_call_id,
        tool_name: &tool,
        raw_input: raw_input.clone(),
        status: data
            .get("status")
            .and_then(Json::as_str)
            .unwrap_or("pending"),
        approval_id: approval_id.as_deref(),
        proposed_at: ts(record)?,
    };
    append(
        state,
        store,
        EventType::ToolProposed,
        record,
        payload::tool_proposed(&input),
    )?;
    state
        .proposal_approval
        .insert(tool_call_id.clone(), approval_id);
    state.proposal_input.insert(tool_call_id.clone(), raw_input);
    state
        .proposal_at
        .insert(tool_call_id, ts(record)?.to_string());
    Ok(())
}

pub(super) fn tool_executed(
    state: &mut ReplayState,
    store: &Store,
    record: &Json,
) -> Result<(), StoreError> {
    let data = data(record)?;
    let tool_call_id = string(data, "tool_call_id")?.to_string();
    let output = data
        .get("output")
        .and_then(Json::as_str)
        .map(str::to_string);
    let started_at = state
        .proposal_at
        .get(&tool_call_id)
        .cloned()
        .unwrap_or_else(|| ts(record).unwrap_or_default().to_string());
    let approval_id = state
        .proposal_approval
        .get(&tool_call_id)
        .cloned()
        .flatten()
        .or_else(|| state.approval_for(string(data, "tool").unwrap_or("")));
    let (command, target) = command_from_input(state.proposal_input.get(&tool_call_id));
    let receipt = Receipt {
        receipt_id: format!("receipt-{tool_call_id}"),
        kind: "execution".to_string(),
        tool_call_id: tool_call_id.clone(),
        approval_id,
        outcome: "executed".to_string(),
        command: command.clone(),
        target: target.clone(),
        output: output.clone(),
        output_truncated: false,
        recorded_at: ts(record)?.to_string(),
        source_form: "embedded".to_string(),
    };
    let input = payload::ToolExecuted {
        tool_call_id,
        tool_name: string(data, "tool")?.to_string(),
        status: data
            .get("status")
            .and_then(Json::as_str)
            .unwrap_or("completed")
            .to_string(),
        started_at,
        ended_at: ts(record)?.to_string(),
        output,
        output_truncated: false,
        receipt,
    };
    append(
        state,
        store,
        EventType::ToolExecuted,
        record,
        payload::tool_executed(&input),
    )
}

pub(super) fn receipt_stored(
    state: &mut ReplayState,
    store: &Store,
    record: &Json,
) -> Result<(), StoreError> {
    let data = data(record)?;
    let tool_call_id = string(data, "tool_call_id")?.to_string();
    let tool = string(data, "tool")?.to_string();
    let output = data
        .get("output")
        .and_then(Json::as_str)
        .map(str::to_string);
    let approval_id = state
        .proposal_approval
        .get(&tool_call_id)
        .cloned()
        .flatten()
        .or_else(|| state.approval_for(&tool));
    let (command, target) = command_from_input(state.proposal_input.get(&tool_call_id));
    let receipt = Receipt {
        receipt_id: data
            .get("receipt_id")
            .and_then(Json::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("receipt-{tool_call_id}")),
        kind: data
            .get("kind")
            .and_then(Json::as_str)
            .unwrap_or("denial")
            .to_string(),
        tool_call_id,
        approval_id,
        outcome: "denied".to_string(),
        command,
        target,
        output,
        output_truncated: false,
        recorded_at: ts(record)?.to_string(),
        source_form: "standalone".to_string(),
    };
    append(
        state,
        store,
        EventType::ReceiptStored,
        record,
        payload::receipt_stored(&receipt),
    )
}
