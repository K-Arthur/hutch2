use serde_json::Value;

use crate::model::RunDetail;
use crate::work::approval::ApprovalView;
use crate::work::receipts::{ReceiptView, TraceRef, receipts_in};

pub const DIFF_GAP_NOTE: &str = "No diff artifact recorded: S1.11's reviewable diff artifact is not on this daemon build. This block shows what the run's records carry (tool.proposed and tool.executed), never an invented artifact.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffLine {
    Add(String),
    Del(String),
    Context(String),
    Note(String),
}

impl DiffLine {
    pub fn prefix(&self) -> &'static str {
        match self {
            Self::Add(_) => "+ ",
            Self::Del(_) => "- ",
            Self::Context(_) => "  ",
            Self::Note(_) => "· ",
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Add(text) | Self::Del(text) | Self::Context(text) | Self::Note(text) => text,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeEntry {
    pub path: String,
    pub tool: String,
    pub tool_call_id: String,
    pub state: String,
    pub approval: String,
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
    pub lines: Vec<DiffLine>,
    pub trace: Option<TraceRef>,
}

impl ChangeEntry {
    pub fn change_counts(&self) -> String {
        match (self.additions, self.deletions) {
            (Some(add), Some(del)) => format!("+{add} -{del}"),
            _ => format!("{} recorded line(s)", self.lines.len()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffView {
    pub run_id: String,
    pub entries: Vec<ChangeEntry>,
    pub artifact_available: bool,
    pub artifact_id: Option<String>,
    pub artifact_state: Option<String>,
    pub note: String,
}

pub fn is_change_tool(tool_name: &str, raw_input: &Value) -> bool {
    let name = tool_name.to_ascii_lowercase();
    let change_name = name.contains("write")
        || name.contains("edit")
        || name.contains("patch")
        || name.contains("create")
        || name.contains("delete")
        || name.contains("remove");
    if !change_name {
        return false;
    }
    [
        "path",
        "file",
        "command",
        "patch",
        "diff",
        "content",
        "old_string",
        "new_string",
    ]
    .iter()
    .any(|key| raw_input.get(key).is_some())
}

pub fn build_diff(detail: &RunDetail, approvals: &[ApprovalView]) -> DiffView {
    if let Some(artifact) = artifact::artifact_from_detail(detail) {
        let note = format!(
            "S1.11 diff artifact {} · state {}",
            artifact.id, artifact.state
        );
        return artifact::finish_view(&detail.run.id, artifact, note);
    }
    DiffView {
        run_id: detail.run.id.clone(),
        entries: record_entries(detail, approvals),
        artifact_available: false,
        artifact_id: None,
        artifact_state: None,
        note: DIFF_GAP_NOTE.to_string(),
    }
}

fn record_entries(detail: &RunDetail, approvals: &[ApprovalView]) -> Vec<ChangeEntry> {
    let receipts = receipts_in(detail);
    let mut entries = Vec::new();
    for event in &detail.events {
        if event.get("type").and_then(Value::as_str) != Some("tool.proposed") {
            continue;
        }
        let Some(payload) = event.get("payload") else {
            continue;
        };
        let tool_name = payload
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("tool");
        let raw = payload.get("raw_input").unwrap_or(&Value::Null);
        if !is_change_tool(tool_name, raw) {
            continue;
        }
        let tool_call_id = payload
            .get("tool_call_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let join = detail
            .tool_calls
            .iter()
            .find(|join| join.tool_call_id == tool_call_id);
        let receipt = find_receipt(&receipts, detail, join, &tool_call_id);
        entries.push(record_entry(
            event,
            detail,
            approvals,
            join,
            receipt,
            raw,
            tool_name,
            tool_call_id,
        ));
    }
    entries
}

#[allow(clippy::too_many_arguments)]
fn record_entry(
    event: &Value,
    detail: &RunDetail,
    approvals: &[ApprovalView],
    join: Option<&crate::model::ToolCallJoin>,
    receipt: Option<ReceiptView>,
    raw: &Value,
    tool_name: &str,
    tool_call_id: String,
) -> ChangeEntry {
    let approval_id = join
        .and_then(|join| join.approval.as_ref().map(|item| item.approval_id.clone()))
        .or_else(|| receipt.as_ref().and_then(|item| item.approval_id.clone()));
    let path = change_path(raw, receipt.as_ref(), tool_name);
    let (lines, additions, deletions) = change_lines(raw, receipt.as_ref(), tool_name, &path);
    ChangeEntry {
        path,
        tool: tool_name.to_string(),
        tool_call_id,
        state: step_state(join, detail, receipt.as_ref()),
        approval: approval_label(&approval_id, approvals, join),
        additions,
        deletions,
        lines,
        trace: receipt
            .as_ref()
            .map(|receipt| receipt.trace.clone())
            .or_else(|| Some(TraceRef::from_event(event))),
    }
}

fn find_receipt(
    receipts: &[ReceiptView],
    detail: &RunDetail,
    join: Option<&crate::model::ToolCallJoin>,
    tool_call_id: &str,
) -> Option<ReceiptView> {
    if let Some(join) = join
        && let Some(receipt_join) = &join.receipt
    {
        if let Some(found) = receipts.iter().find(|receipt| {
            receipt.receipt_id == receipt_join.receipt_id
                || (receipt.trace.run_seq == Some(u64::from(receipt_join.run_seq))
                    && receipt.tool_call_id == tool_call_id)
        }) {
            return Some(found.clone());
        }
        return Some(ReceiptView {
            receipt_id: receipt_join.receipt_id.clone(),
            kind: receipt_join.kind.clone(),
            outcome: receipt_join.outcome.clone(),
            source_form: receipt_join.source_form.clone(),
            approval_id: receipt_join.approval_id.clone(),
            tool_call_id: tool_call_id.to_string(),
            trace: TraceRef {
                kind: "tool_calls join".to_string(),
                run_seq: Some(u64::from(receipt_join.run_seq)),
                store_seq: None,
                source: String::new(),
            },
            ..ReceiptView::default()
        });
    }
    receipts
        .iter()
        .find(|receipt| receipt.tool_call_id == tool_call_id)
        .cloned()
        .or_else(|| {
            detail
                .events
                .iter()
                .find(|event| {
                    event.get("type").and_then(Value::as_str) == Some("tool.executed")
                        && event
                            .pointer("/payload/tool_call_id")
                            .and_then(Value::as_str)
                            == Some(tool_call_id)
                })
                .and_then(ReceiptView::from_event)
        })
}

fn approval_label(
    approval_id: &Option<String>,
    approvals: &[ApprovalView],
    join: Option<&crate::model::ToolCallJoin>,
) -> String {
    if let Some(id) = approval_id
        && let Some(view) = approvals.iter().find(|view| &view.id == id)
    {
        return match view.state.as_str() {
            "pending" => "parked · waiting on you".to_string(),
            "approved" => format!(
                "approved ({})",
                view.decision.as_deref().unwrap_or("recorded")
            ),
            other => other.to_string(),
        };
    }
    let decision = join
        .and_then(|join| join.approval.as_ref())
        .and_then(|item| item.decision.as_deref());
    match decision {
        Some("approve_once") => "approved once".to_string(),
        Some("approve_class") => "approved as class".to_string(),
        Some("deny") => "denied".to_string(),
        Some(other) => other.to_string(),
        None if approval_id.is_some() => "parked · waiting on you".to_string(),
        None => "no approval".to_string(),
    }
}

fn step_state(
    join: Option<&crate::model::ToolCallJoin>,
    detail: &RunDetail,
    receipt: Option<&ReceiptView>,
) -> String {
    if let Some(receipt) = receipt {
        if receipt.kind == "denial" || receipt.outcome == "denied" {
            return "denied".to_string();
        }
        if receipt.outcome == "failed" {
            return "failed".to_string();
        }
        return "done".to_string();
    }
    if join
        .and_then(|join| join.approval.as_ref())
        .and_then(|approval| approval.decision.as_deref())
        == Some("deny")
    {
        return "denied".to_string();
    }
    if detail.run.terminal {
        "proposed · no execution record".to_string()
    } else if join
        .and_then(|join| join.approval.as_ref())
        .is_some_and(|approval| approval.decision.is_none())
    {
        "parked".to_string()
    } else {
        "running or proposed".to_string()
    }
}

mod artifact;
mod lines;

use lines::{change_lines, change_path};

#[cfg(test)]
mod tests;
