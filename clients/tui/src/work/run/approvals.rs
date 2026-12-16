use serde_json::Value;

use crate::model::RunDetail;
use crate::work::receipts::TraceRef;
use crate::work::time::is_expired;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunApprovalRecord {
    pub approval_id: String,
    pub action_class: String,
    pub action_tool: String,
    pub target: String,
    pub state: String,
    pub decision: Option<String>,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub expires_at: String,
    pub policy_reason: Option<String>,
    pub standing_rule_id: Option<String>,
    pub terminal_reason: Option<String>,
    pub requested_trace: TraceRef,
    pub decided_trace: Option<TraceRef>,
    pub terminal_trace: Option<TraceRef>,
}

pub(super) fn build_approvals(detail: &RunDetail, now: i64) -> Vec<RunApprovalRecord> {
    detail
        .events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some("approval.requested"))
        .filter_map(|event| build_approval(detail, event, now))
        .collect()
}

fn build_approval(detail: &RunDetail, event: &Value, now: i64) -> Option<RunApprovalRecord> {
    let payload = event.get("payload")?;
    let approval_id = payload.get("approval_id").and_then(Value::as_str)?;
    let mut record = RunApprovalRecord {
        approval_id: approval_id.to_string(),
        action_class: nested_text(payload, "/action/class"),
        action_tool: nested_text(payload, "/action/tool"),
        target: nested_text(payload, "/target/value"),
        state: "pending".to_string(),
        expires_at: text_option(payload, "expires_at").unwrap_or_default(),
        policy_reason: text_option(payload, "policy_reason"),
        requested_trace: TraceRef::from_event(event),
        ..RunApprovalRecord::default()
    };
    if is_expired(&record.expires_at, now) {
        record.state = "expired".to_string();
    }
    for other in &detail.events {
        let Some(other_payload) = other.get("payload") else {
            continue;
        };
        if other_payload.get("approval_id").and_then(Value::as_str) != Some(approval_id) {
            continue;
        }
        apply_approval_record(&mut record, other, other_payload);
    }
    Some(record)
}

fn apply_approval_record(record: &mut RunApprovalRecord, event: &Value, payload: &Value) {
    match event.get("type").and_then(Value::as_str) {
        Some("approval.decided") => apply_decision(record, event, payload),
        Some("approval.expired") | Some("approval.withdrawn") => {
            apply_terminal(record, event, payload)
        }
        _ => {}
    }
}

fn apply_decision(record: &mut RunApprovalRecord, event: &Value, payload: &Value) {
    let decision = text_option(payload, "decision");
    record.state = if decision.as_deref() == Some("deny") {
        "denied".to_string()
    } else {
        "approved".to_string()
    };
    record.decision = decision;
    record.decided_by = text_option(payload, "decided_by");
    record.decided_at = text_option(payload, "decided_at");
    record.standing_rule_id = text_option(payload, "standing_rule_id");
    record.decided_trace = Some(TraceRef::from_event(event));
}

fn apply_terminal(record: &mut RunApprovalRecord, event: &Value, payload: &Value) {
    record.state = payload
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("expired")
        .to_string();
    record.terminal_reason = text_option(payload, "reason");
    record.terminal_trace = Some(TraceRef::from_event(event));
}

fn nested_text(payload: &Value, pointer: &str) -> String {
    payload
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn text_option(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}
