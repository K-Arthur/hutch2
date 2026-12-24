use serde_json::Value;

use crate::model::{RunDetail, RunSummary};
use crate::work::receipts::{ReceiptView, TraceRef, receipts_in};

mod approvals;

use crate::work::spend::{SpendAmount, run_spend};
pub use approvals::RunApprovalRecord;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunStep {
    pub tool_call_id: String,
    pub tool_name: String,
    pub summary: String,
    pub state: String,
    pub approval_word: Option<String>,
    pub approval_id: Option<String>,
    pub receipt_id: Option<String>,
    pub receipt_outcome: Option<String>,
    pub proposed_trace: Option<TraceRef>,
    pub executed_trace: Option<TraceRef>,
    pub receipt_trace: Option<TraceRef>,
    pub trace_label: String,
}

impl RunStep {
    pub fn state_word(&self) -> &str {
        match self.state.as_str() {
            "done" => "done",
            "failed" => "failed",
            "denied" => "denied",
            "parked" => "parked waiting on you",
            "approved" => "approved · no execution record yet",
            "proposed" => "proposed · no execution record",
            "running" => "running",
            other => other,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateRecord {
    pub kind: String,
    pub text: String,
    pub trace: TraceRef,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunDetailView {
    pub run_id: String,
    pub prompt: String,
    pub state: String,
    pub terminal: bool,
    pub stop_reason: Option<String>,
    pub created_at: String,
    pub ended_at: Option<String>,
    pub bot_id: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub execution_mode: String,
    pub verification: Option<Value>,
    pub persistent_steps: Option<u64>,
    pub spend: SpendAmount,
    pub states: Vec<StateRecord>,
    pub approvals: Vec<RunApprovalRecord>,
    pub steps: Vec<RunStep>,
    pub receipts: Vec<ReceiptView>,
    pub unmapped_count: usize,
}

impl RunDetailView {
    pub fn persistent_line(&self) -> Option<String> {
        if self.execution_mode != "persistent" {
            return None;
        }
        let verification = match &self.verification {
            Some(value) => {
                let verified = value.get("verified").and_then(Value::as_bool) == Some(true);
                let basis = value
                    .get("basis")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let attempts = value.get("attempts").and_then(Value::as_u64).unwrap_or(0);
                format!(
                    "{} · {basis} · {attempts} attempt(s)",
                    if verified { "verified" } else { "not verified" }
                )
            }
            None => "verification pending".to_string(),
        };
        Some(format!(
            "PERSISTENT · {} step(s) · {verification} · esc stops an active run",
            self.persistent_steps.unwrap_or(0)
        ))
    }

    pub fn state_summary(&self) -> String {
        match self.state.as_str() {
            "interrupted" => {
                "interrupted — the daemon ended before the prompt response".to_string()
            }
            "cancelled" => format!(
                "cancelled — stopped at your request{}",
                self.stop_reason
                    .as_ref()
                    .map(|reason| format!(" (stop_reason {reason})"))
                    .unwrap_or_default()
            ),
            other => format!(
                "{other}{}",
                self.stop_reason
                    .as_ref()
                    .map(|reason| format!(" · stop_reason {reason}"))
                    .unwrap_or_default()
            ),
        }
    }
}

pub fn build_run_detail(detail: &RunDetail, now: i64) -> RunDetailView {
    let receipts = receipts_in(detail);
    let execution_mode = if detail.run.execution_mode.trim().is_empty() {
        "standard".to_string()
    } else {
        detail.run.execution_mode.clone()
    };
    let ended = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some("run.ended"))
        .and_then(|event| event.get("payload"));
    let verification = detail.run.verification.clone().or_else(|| {
        ended
            .and_then(|payload| payload.get("verification"))
            .filter(|value| !value.is_null())
            .cloned()
    });
    let persistent_steps = detail
        .run
        .persistent_state
        .as_ref()
        .and_then(|state| state.get("steps"))
        .and_then(Value::as_u64)
        .or_else(|| {
            ended
                .and_then(|payload| payload.get("persistent_steps"))
                .and_then(Value::as_u64)
        });
    RunDetailView {
        run_id: detail.run.id.clone(),
        prompt: detail.run.prompt.clone(),
        state: detail.run.state.clone(),
        terminal: detail.run.terminal,
        stop_reason: detail.run.stop_reason.clone(),
        created_at: detail.run.created_at.clone(),
        ended_at: detail.run.ended_at.clone(),
        bot_id: detail.run.bot_id.clone(),
        model: detail.run.model.clone(),
        provider: detail.run.provider.clone(),
        execution_mode,
        verification,
        persistent_steps,
        spend: run_spend(detail),
        states: build_states(detail),
        approvals: approvals::build_approvals(detail, now),
        steps: build_steps(detail, &receipts),
        receipts,
        unmapped_count: detail.unmapped.len(),
    }
}

fn build_steps(detail: &RunDetail, receipts: &[ReceiptView]) -> Vec<RunStep> {
    let mut steps: Vec<RunStep> = detail
        .tool_calls
        .iter()
        .map(|join| step_for_join(detail, receipts, join))
        .collect();
    steps.sort_by_key(|step| {
        step.proposed_trace
            .as_ref()
            .and_then(|trace| trace.run_seq)
            .unwrap_or(0)
    });
    steps
}

fn step_for_join(
    detail: &RunDetail,
    receipts: &[ReceiptView],
    join: &crate::model::ToolCallJoin,
) -> RunStep {
    let proposed = detail.events.iter().find(|event| {
        event.get("type").and_then(Value::as_str) == Some("tool.proposed")
            && event
                .pointer("/payload/tool_call_id")
                .and_then(Value::as_str)
                == Some(join.tool_call_id.as_str())
    });
    let raw = proposed
        .and_then(|event| event.pointer("/payload/raw_input"))
        .cloned()
        .unwrap_or(Value::Null);
    let receipt = find_receipt(receipts, join);
    let executed = detail.events.iter().find(|event| {
        event.get("type").and_then(Value::as_str) == Some("tool.executed")
            && event
                .pointer("/payload/tool_call_id")
                .and_then(Value::as_str)
                == Some(join.tool_call_id.as_str())
    });
    let trace = receipt
        .as_ref()
        .map(|item| item.trace.label())
        .or_else(|| executed.map(|event| TraceRef::from_event(event).label()))
        .or_else(|| proposed.map(|event| TraceRef::from_event(event).label()))
        .unwrap_or_default();
    RunStep {
        tool_call_id: join.tool_call_id.clone(),
        tool_name: join.tool_name.clone(),
        summary: step_summary(&raw, receipt.as_ref()),
        state: step_state(join, receipt.as_ref(), detail.run.terminal),
        approval_word: approval_word(join),
        approval_id: join.approval.as_ref().map(|item| item.approval_id.clone()),
        receipt_id: receipt.as_ref().map(|item| item.receipt_id.clone()),
        receipt_outcome: receipt.as_ref().map(|item| item.outcome_word().to_string()),
        proposed_trace: proposed.map(TraceRef::from_event),
        executed_trace: executed.map(TraceRef::from_event),
        receipt_trace: receipt.as_ref().map(|item| item.trace.clone()),
        trace_label: trace,
    }
}

fn find_receipt(
    receipts: &[ReceiptView],
    join: &crate::model::ToolCallJoin,
) -> Option<ReceiptView> {
    let item = join.receipt.as_ref()?;
    receipts
        .iter()
        .find(|receipt| {
            receipt.receipt_id == item.receipt_id
                || receipt.trace.run_seq == Some(u64::from(item.run_seq))
        })
        .cloned()
        .or_else(|| {
            Some(ReceiptView {
                receipt_id: item.receipt_id.clone(),
                kind: item.kind.clone(),
                outcome: item.outcome.clone(),
                source_form: item.source_form.clone(),
                approval_id: item.approval_id.clone(),
                tool_call_id: join.tool_call_id.clone(),
                trace: TraceRef {
                    kind: "tool_calls join".to_string(),
                    run_seq: Some(u64::from(item.run_seq)),
                    store_seq: None,
                    source: String::new(),
                },
                ..ReceiptView::default()
            })
        })
}

fn step_state(
    join: &crate::model::ToolCallJoin,
    receipt: Option<&ReceiptView>,
    terminal: bool,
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
    let decision = join
        .approval
        .as_ref()
        .and_then(|approval| approval.decision.as_deref());
    match decision {
        Some("deny") => "denied".to_string(),
        Some("approve_once") | Some("approve_class") => "approved".to_string(),
        _ if join.approval.is_some() && !terminal => "parked".to_string(),
        _ if terminal => "proposed".to_string(),
        _ => "running".to_string(),
    }
}

fn approval_word(join: &crate::model::ToolCallJoin) -> Option<String> {
    let approval = join.approval.as_ref()?;
    let text = match approval.decision.as_deref() {
        Some("approve_once") => "approved once",
        Some("approve_class") => "approved class",
        Some("deny") => "denied",
        Some(other) => other,
        None => "parked",
    };
    let by = approval
        .decided_by
        .as_deref()
        .map(|value| format!(" by {value}"))
        .unwrap_or_default();
    Some(format!("{text}{by}"))
}

fn step_summary(raw: &Value, receipt: Option<&ReceiptView>) -> String {
    if let Some(receipt) = receipt {
        let action = receipt.action_summary();
        if !action.trim().is_empty() {
            return action;
        }
    }
    for key in ["command", "path", "url", "file"] {
        if let Some(value) = raw.get(key).and_then(Value::as_str) {
            return value.to_string();
        }
    }
    if let Some(output) = receipt
        .map(|item| item.output_text())
        .filter(|text| !text.is_empty())
    {
        return output;
    }
    raw.to_string()
}

fn build_states(detail: &RunDetail) -> Vec<StateRecord> {
    let mut states = Vec::new();
    for event in &detail.events {
        match event.get("type").and_then(Value::as_str) {
            Some("run.started") => {
                let backend = event
                    .pointer("/payload/backend")
                    .and_then(Value::as_str)
                    .unwrap_or("backend not recorded");
                states.push(StateRecord {
                    kind: "run.started".to_string(),
                    text: format!("started · {backend}"),
                    trace: TraceRef::from_event(event),
                });
            }
            Some("run.ended") => {
                let stop_reason = event
                    .pointer("/payload/stop_reason")
                    .and_then(Value::as_str)
                    .unwrap_or("error");
                let settled = if detail.run.state == "interrupted" {
                    "interrupted".to_string()
                } else {
                    detail.run.state.clone()
                };
                states.push(StateRecord {
                    kind: "run.ended".to_string(),
                    text: format!("{settled} · stop_reason {stop_reason}"),
                    trace: TraceRef::from_event(event),
                });
            }
            _ => {}
        }
    }
    if states.is_empty() {
        states.push(StateRecord {
            kind: "run".to_string(),
            text: format!("{} · terminal {}", detail.run.state, detail.run.terminal),
            trace: TraceRef {
                kind: "run".to_string(),
                run_seq: None,
                store_seq: None,
                source: "api detail run".to_string(),
            },
        });
    }
    states
}

pub fn short_id(id: &str) -> String {
    id.rsplit_once('-')
        .map(|(_, tail)| tail.to_string())
        .filter(|tail| !tail.is_empty())
        .unwrap_or_else(|| id.chars().take(12).collect())
}

pub fn run_summary_view(run: &RunSummary) -> String {
    format!("{} · {} · {}", short_id(&run.id), run.bot_id, run.state)
}

#[cfg(test)]
mod tests;
