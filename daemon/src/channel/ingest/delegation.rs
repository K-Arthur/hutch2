//! `delegation.ended`: written when the `delegate` tool call that policy let
//! through finishes, or for any still open when the turn's run ends, so a
//! delegation never stays open past its run.

use crate::json::Json;
use crate::store::{EventType, RecordDraft};
use crate::time::now_rfc3339;

use super::{Ingest, RunBuffer};

pub(super) const TOOL: &str = "delegate";
/// What ZeroClaw puts in a tool result when the turn was cancelled while
/// the tool ran; it still reports the tool call as completed.
const INTERRUPTED: &str = "[interrupted by user";

/// The delegation's outcome from its tool call's status and output.
pub(super) fn outcome<'a>(status: &'a str, output: Option<&str>) -> &'a str {
    if output.is_some_and(|text| text.trim_start().starts_with(INTERRUPTED)) {
        "cancelled"
    } else {
        status
    }
}

/// Ends the oldest open delegation of the run with the tool call that
/// finished. ZeroClaw's approval id differs from its tool call id, so the
/// two join by sequence, as approvals and tool calls do everywhere in C3.
pub(super) fn end_one(ingest: &Ingest, run: &RunBuffer, tool_call_id: &str, outcome: &str) {
    if let Some(approval) = open_calls(ingest, &run.run_id).first() {
        append(ingest, run, approval, Some(tool_call_id), outcome);
    }
}

/// Ends every delegation of the run still open.
pub(super) fn end_open(ingest: &Ingest, run: &RunBuffer, stop_reason: &str) {
    let outcome = if stop_reason == "end_turn" {
        "failed"
    } else {
        "cancelled"
    };
    for approval in open_calls(ingest, &run.run_id) {
        append(ingest, run, &approval, None, outcome);
    }
}

fn open_calls(ingest: &Ingest, run_id: &str) -> Vec<String> {
    let Ok(records) = ingest.store.run_records(run_id) else {
        return Vec::new();
    };
    let mut open: Vec<String> = Vec::new();
    for record in &records {
        let call = record
            .get("payload")
            .and_then(|payload| payload.get("approval_id"))
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        match record.get("type").and_then(Json::as_str) {
            Some("delegation.started") => open.push(call),
            Some("delegation.ended") => open.retain(|id| *id != call),
            _ => {}
        }
    }
    open
}

fn append(
    ingest: &Ingest,
    run: &RunBuffer,
    approval_id: &str,
    tool_call_id: Option<&str>,
    outcome: &str,
) {
    let payload = Json::object(vec![
        ("approval_id", Json::string(approval_id)),
        ("tool_call_id", Json::from(tool_call_id.map(str::to_string))),
        ("outcome", Json::string(outcome)),
    ]);
    let draft = RecordDraft::new(
        EventType::DelegationEnded,
        &run.run_id,
        now_rfc3339(),
        ingest.source(),
        payload,
    )
    .with_session(&run.session_id);
    if let Err(error) = ingest.append(draft) {
        eprintln!("hutch channel ingest: cannot store delegation.ended: {error}");
    }
}
