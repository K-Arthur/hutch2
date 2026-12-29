use crate::json::Json;
use crate::store::payload::{self, ToolExecuted, ToolProposed};
use crate::store::{EventType, RecordDraft};
use crate::time::now_rfc3339;

use super::{Ingest, Proposal, RunBuffer};

pub(super) fn tool_call(ingest: &Ingest, run: &mut RunBuffer, update: &Json, message: &Json) {
    let Some(id) = update.get("toolCallId").and_then(Json::as_str) else {
        return;
    };
    if id.is_empty() || run.proposals.contains_key(id) {
        return;
    }
    if is_turn_cancelled(update) {
        ingest.unmapped(
            &run.run_id,
            "synthetic turn-cancelled system event (toolCallId prefix + kind=think, not localized marker text): not a tool call and no C3 system-event type",
            message,
        );
        return;
    }
    let name = tool_name(update);
    if is_bridge_tool(&name) {
        return;
    }
    let approval_id = take_approval(ingest, run, &name);
    run.proposals.insert(
        id.to_string(),
        Proposal {
            tool_call_id: id.to_string(),
            tool_name: name,
            raw_input: object_or_empty(update.get("rawInput")),
            merged: false,
            occurred_at: now_rfc3339(),
            approval_id,
        },
    );
}

pub(super) fn tool_update(ingest: &Ingest, run: &mut RunBuffer, update: &Json, _message: &Json) {
    let Some(id) = update.get("toolCallId").and_then(Json::as_str) else {
        return;
    };
    let status = update
        .get("status")
        .and_then(Json::as_str)
        .unwrap_or("running")
        .to_string();
    let name = update
        .get("name")
        .and_then(Json::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            run.proposals
                .get(id)
                .map(|proposal| proposal.tool_name.clone())
                .unwrap_or_else(|| "tool".to_string())
        });
    if is_bridge_tool(&name) {
        return;
    }
    let mut proposal = run.proposals.get(id).cloned().unwrap_or(Proposal {
        tool_call_id: id.to_string(),
        tool_name: name,
        raw_input: Json::Object(Vec::new()),
        merged: false,
        occurred_at: now_rfc3339(),
        approval_id: take_approval(ingest, run, "tool"),
    });
    if let Some(incoming) = update.get("rawInput")
        && incoming.as_object().is_some()
    {
        proposal.raw_input = merge(proposal.raw_input.clone(), incoming);
    }
    if proposal.approval_id.is_none() {
        proposal.approval_id = take_approval(ingest, run, &proposal.tool_name);
    }
    if !proposal.merged {
        proposal.merged = true;
        append_proposal(ingest, run, &proposal);
    }
    if terminal(&status) {
        append_terminal(ingest, run, &proposal, update, &status);
    }
    run.proposals.insert(id.to_string(), proposal);
}

/// Bridge tools are recorded by the daemon itself when it gates and runs them,
/// with their receipts. The agent's own report of the same call would double
/// every count, so it is not stored.
fn is_bridge_tool(name: &str) -> bool {
    crate::agent_bridge::permission_tool(name).is_some()
}

fn append_proposal(ingest: &Ingest, run: &RunBuffer, proposal: &Proposal) {
    let payload = payload::tool_proposed(&ToolProposed {
        tool_call_id: &proposal.tool_call_id,
        tool_name: &proposal.tool_name,
        raw_input: proposal.raw_input.clone(),
        status: "pending",
        approval_id: proposal.approval_id.as_deref(),
        proposed_at: &proposal.occurred_at,
    });
    let draft = RecordDraft::new(
        EventType::ToolProposed,
        &run.run_id,
        &proposal.occurred_at,
        ingest.source(),
        payload,
    )
    .with_session(&run.session_id);
    if let Err(error) = ingest.append(draft) {
        eprintln!("hutch channel ingest: cannot store tool.proposed: {error}");
    }
}

fn append_terminal(
    ingest: &Ingest,
    run: &RunBuffer,
    proposal: &Proposal,
    update: &Json,
    status: &str,
) {
    let output = output_text(update);
    let denied = output
        .as_deref()
        .is_some_and(|text| text.to_ascii_lowercase().contains("denied by user"));
    let (command, target) = command_target(&proposal.raw_input);
    if denied {
        store_denial(ingest, run, proposal, output, command, target);
        return;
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
    let delegated = super::delegation::outcome(tool_status, output.as_deref());
    let mut receipt = ingest.receipt(
        &proposal.tool_call_id,
        "execution",
        outcome,
        proposal.approval_id.clone(),
        output.clone(),
        "embedded",
    );
    receipt.command = command;
    receipt.target = target;
    let payload = payload::tool_executed(&ToolExecuted {
        tool_call_id: proposal.tool_call_id.clone(),
        tool_name: proposal.tool_name.clone(),
        status: tool_status.to_string(),
        started_at: proposal.occurred_at.clone(),
        ended_at: now_rfc3339(),
        output,
        output_truncated: false,
        receipt,
    });
    store_event(ingest, run, EventType::ToolExecuted, payload);
    if proposal.tool_name == super::delegation::TOOL {
        super::delegation::end_one(ingest, run, &proposal.tool_call_id, delegated);
    }
}

fn store_denial(
    ingest: &Ingest,
    run: &RunBuffer,
    proposal: &Proposal,
    output: Option<String>,
    command: Option<String>,
    target: Option<String>,
) {
    let mut receipt = ingest.receipt(
        &proposal.tool_call_id,
        "denial",
        "denied",
        proposal.approval_id.clone(),
        output,
        "standalone",
    );
    receipt.command = command;
    receipt.target = target;
    store_event(
        ingest,
        run,
        EventType::ReceiptStored,
        payload::receipt_stored(&receipt),
    );
}

fn store_event(ingest: &Ingest, run: &RunBuffer, event_type: EventType, payload: Json) {
    let draft = RecordDraft::new(
        event_type,
        &run.run_id,
        now_rfc3339(),
        ingest.source(),
        payload,
    )
    .with_session(&run.session_id);
    if let Err(error) = ingest.append(draft) {
        eprintln!("hutch channel ingest: cannot store tool result: {error}");
    }
}

fn take_approval(ingest: &Ingest, run: &mut RunBuffer, tool: &str) -> Option<String> {
    let records = ingest.store().records().ok()?;
    let approval_id = records
        .iter()
        .filter(|record| {
            record.get("type").and_then(Json::as_str) == Some("approval.requested")
                && record.get("run_id").and_then(Json::as_str) == Some(run.run_id.as_str())
        })
        .filter(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("action"))
                .and_then(|action| action.get("tool"))
                .and_then(Json::as_str)
                == Some(tool)
        })
        .filter_map(|record| {
            record
                .get("payload")
                .and_then(|payload| payload.get("approval_id"))
                .and_then(Json::as_str)
        })
        .rfind(|id| !run.consumed_approvals.contains(*id))?
        .to_string();
    run.consumed_approvals.insert(approval_id.clone());
    Some(approval_id)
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
    matches!(status, "completed" | "failed")
}

fn object_or_empty(value: Option<&Json>) -> Json {
    match value {
        Some(value) if value.as_object().is_some() => value.clone(),
        _ => Json::Object(Vec::new()),
    }
}

fn merge(mut current: Json, incoming: &Json) -> Json {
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
    current = Json::Object(target);
    current
}

pub(super) fn tool_name(tool_call: &Json) -> String {
    if let Some(name) = tool_call
        .get("rawInput")
        .and_then(|input| input.get("tool"))
        .and_then(Json::as_str)
    {
        return name.to_string();
    }
    if let Some(name) = tool_call.get("name").and_then(Json::as_str) {
        return name.to_string();
    }
    summary_text(tool_call)
        .trim_start_matches("Approve ")
        .trim_end_matches('?')
        .to_string()
}

pub(super) fn summary_text(tool_call: &Json) -> String {
    let mut parts = Vec::new();
    if let Some(blocks) = tool_call.get("content").and_then(Json::as_array) {
        for block in blocks {
            if let Some(text) = block
                .get("content")
                .and_then(|content| content.get("text"))
                .and_then(Json::as_str)
            {
                parts.push(text.to_string());
            } else if let Some(text) = block.get("text").and_then(Json::as_str) {
                parts.push(text.to_string());
            }
        }
    }
    if parts.is_empty()
        && let Some(title) = tool_call.get("title").and_then(Json::as_str)
    {
        return title.to_string();
    }
    parts.join(" · ")
}

fn command_target(input: &Json) -> (Option<String>, Option<String>) {
    let command = input.get("command").and_then(Json::as_str);
    let url = input.get("url").and_then(Json::as_str);
    let path = input.get("path").and_then(Json::as_str);
    let target = command.or(url).or(path).map(str::to_string);
    let command = command.or(url).map(str::to_string);
    (command, target)
}

fn output_text(update: &Json) -> Option<String> {
    if let Some(text) = update.get("rawOutput").and_then(Json::as_str) {
        return Some(text.to_string());
    }
    if let Some(text) = update.get("body").and_then(Json::as_str) {
        return Some(text.to_string());
    }
    if let Some(blocks) = update.get("content").and_then(Json::as_array) {
        let parts: Vec<&str> = blocks
            .iter()
            .filter_map(|block| {
                block
                    .get("content")
                    .and_then(|content| content.get("text"))
                    .and_then(Json::as_str)
                    .or_else(|| block.get("text").and_then(Json::as_str))
            })
            .collect();
        if !parts.is_empty() {
            return Some(parts.join("\n"));
        }
    }
    None
}
