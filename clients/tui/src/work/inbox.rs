use serde_json::Value;

use crate::model::RunDetail;
use crate::work::approval::{ApprovalView, PolicyView, Refusal, why_text};
use crate::work::receipts::{ReceiptView, TraceRef, receipts_in};
use crate::work::time::is_expired;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchingView {
    pub low_risk: bool,
    pub batched: bool,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evidence {
    pub requested: Option<TraceRef>,
    pub decided: Option<TraceRef>,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub decision: Option<String>,
    pub standing_rule_id: Option<String>,
    pub terminal: Option<TraceRef>,
    pub terminal_reason: Option<String>,
    pub executions: Vec<ReceiptView>,
    pub denials: Vec<ReceiptView>,
}

#[derive(Clone, Debug)]
pub struct ApprovalCard {
    pub approval: ApprovalView,
    pub policy: Option<PolicyView>,
    pub policy_trace: Option<TraceRef>,
    pub batching: BatchingView,
    pub evidence: Evidence,
    pub refusal: Option<String>,
}

impl ApprovalCard {
    pub fn barred(&self) -> Option<Refusal> {
        self.approval.barred_refusal()
    }

    pub fn refusal_text(&self) -> Option<String> {
        if let Some(refusal) = &self.refusal {
            return Some(format!(
                "Approve class refused: {refusal}. The approval is still pending; it can be approved once or denied."
            ));
        }
        self.barred().map(|refusal| {
            format!(
                "Approve class is refused: {} {}. S1.6 returns {} and the approval stays pending; approve once or deny.",
                self.approval.action.class, refusal.text, refusal.code
            )
        })
    }

    pub fn why(&self) -> String {
        why_text(&self.approval, self.policy.as_ref())
    }

    pub fn outcome_text(&self, now: i64) -> String {
        let approval = &self.approval;
        if approval.state == "pending" && is_expired(&approval.expires_at, now) {
            return "expired · cannot be decided · the action never runs".to_string();
        }
        match approval.state.as_str() {
            "pending" => format!("waiting on you · {}", approval.expiry_text(now)),
            "approved" => self.approved_outcome(),
            "denied" => self.denied_outcome(),
            "expired" => self.expired_outcome(),
            "withdrawn" => self.withdrawn_outcome(),
            other => format!("state {other}"),
        }
    }

    fn approved_outcome(&self) -> String {
        match self.evidence.executions.len() {
            0 => "approved · no execution record in the store yet".to_string(),
            1 => {
                let receipt = &self.evidence.executions[0];
                format!(
                    "executed once · receipt {} · {} · {}",
                    receipt.receipt_id,
                    receipt.trace.label(),
                    receipt.outcome_word()
                )
            }
            count => format!("approved · {count} execution receipts in the store (expected one)"),
        }
    }

    fn denied_outcome(&self) -> String {
        if let Some(receipt) = self.evidence.denials.first() {
            format!(
                "denied · nothing ran · denial receipt {} · {}",
                receipt.receipt_id,
                receipt.trace.label()
            )
        } else {
            "denied · nothing ran".to_string()
        }
    }

    fn expired_outcome(&self) -> String {
        match self.evidence.terminal_reason.as_deref() {
            Some(reason) if !reason.is_empty() => {
                format!("expired · cannot be decided · {reason}")
            }
            _ => "expired · cannot be decided · the action never runs".to_string(),
        }
    }

    fn withdrawn_outcome(&self) -> String {
        match self.evidence.terminal_reason.as_deref() {
            Some(reason) if !reason.is_empty() => format!("withdrawn · {reason}"),
            _ => "withdrawn · run ended before a decision".to_string(),
        }
    }

    pub fn outcome_short(&self, now: i64) -> String {
        let approval = &self.approval;
        if approval.state == "pending" && is_expired(&approval.expires_at, now) {
            return "expired · cannot be decided".to_string();
        }
        match approval.state.as_str() {
            "pending" => format!("waiting · {}", approval.expiry_text(now)),
            "approved" => match self.evidence.executions.len() {
                0 => "approved · no execution record yet".to_string(),
                1 => format!(
                    "executed once · receipt {}",
                    self.evidence.executions[0].receipt_id
                ),
                count => format!("approved · {count} execution receipts"),
            },
            "denied" => "denied · nothing ran".to_string(),
            "expired" => "expired · cannot be decided".to_string(),
            "withdrawn" => "withdrawn".to_string(),
            other => format!("state {other}"),
        }
    }

    pub fn decision_trace_label(&self) -> String {
        let mut parts = Vec::new();
        if let Some(trace) = &self.evidence.requested {
            parts.push(format!("request {}", trace.label()));
        }
        if let Some(trace) = &self.evidence.decided {
            parts.push(format!("decision {}", trace.label()));
        }
        if let Some(trace) = &self.evidence.terminal {
            parts.push(format!("terminal {}", trace.label()));
        }
        parts.join(" · ")
    }
}

pub fn find_approval_request<'a>(detail: &'a RunDetail, approval_id: &str) -> Option<&'a Value> {
    detail.events.iter().find(|event| {
        event.get("type").and_then(Value::as_str) == Some("approval.requested")
            && event
                .pointer("/payload/approval_id")
                .and_then(Value::as_str)
                == Some(approval_id)
    })
}

pub fn find_policy_decision<'a>(
    detail: &'a RunDetail,
    approval: &ApprovalView,
) -> Option<(&'a Value, TraceRef)> {
    for event in &detail.events {
        if event.get("type").and_then(Value::as_str) != Some("policy.decision") {
            continue;
        }
        let Some(payload) = event.get("payload") else {
            continue;
        };
        let linked =
            payload.get("approval_id").and_then(Value::as_str) == Some(approval.id.as_str());
        let same_decision = approval.decision_id.as_deref().is_some_and(|wanted| {
            payload
                .pointer("/decision/decision_id")
                .and_then(Value::as_str)
                == Some(wanted)
        });
        if linked || same_decision {
            return Some((event, TraceRef::from_event(event)));
        }
    }
    None
}

pub fn policy_for(
    approval: &ApprovalView,
    detail: Option<&RunDetail>,
) -> Option<(PolicyView, TraceRef)> {
    let detail = detail?;
    let (event, trace) = find_policy_decision(detail, approval)?;
    let payload = event.get("payload")?;
    let policy = PolicyView::from_payload(payload)?;
    Some((policy, trace))
}

pub fn classify_batching(
    class: &str,
    policy: Option<&PolicyView>,
    setting_on: bool,
) -> BatchingView {
    let reason = policy.map(|view| view.reason_code.as_str());
    let park = policy.is_some_and(|view| view.decision == "park");
    let excluded = matches!(
        reason,
        Some("park_cost_unknown" | "park_policy_unavailable" | "park_intent_mismatch")
    );
    let low_risk = park && !excluded && matches!(class, "read" | "write" | "network");
    let batched = low_risk && setting_on;
    let why = if batched {
        format!(
            "{class} is in the low-risk set and policy could check cost, availability and intent"
        )
    } else if low_risk {
        format!("{class} is in the low-risk set, but the batching setting is off")
    } else if !park {
        "the store records no park decision to classify".to_string()
    } else if excluded {
        "the policy could not check cost, availability or intent".to_string()
    } else {
        format!("{class} is not in the low-risk set (read, write, network)")
    };
    BatchingView {
        low_risk,
        batched,
        reason: why,
    }
}

pub fn build_card(
    approval: &ApprovalView,
    detail: Option<&RunDetail>,
    batch_setting: bool,
    refusal: Option<String>,
) -> ApprovalCard {
    let mut policy = None;
    let mut policy_trace = None;
    if let Some((view, trace)) = policy_for(approval, detail) {
        policy = Some(view);
        policy_trace = Some(trace);
    }
    let mut batching = classify_batching(&approval.action.class, policy.as_ref(), batch_setting);
    if approval.is_computer() {
        batching = BatchingView {
            low_risk: false,
            batched: false,
            reason: "a computer approval shows the page and is never batched".to_string(),
        };
    }
    let evidence = detail
        .map(|detail| evidence_for(approval, detail))
        .unwrap_or_default();
    ApprovalCard {
        approval: approval.clone(),
        policy,
        policy_trace,
        batching,
        evidence,
        refusal: refusal.filter(|text| !text.is_empty()),
    }
}

pub fn evidence_for(approval: &ApprovalView, detail: &RunDetail) -> Evidence {
    let mut evidence = Evidence::default();
    if let Some(request) = find_approval_request(detail, &approval.id) {
        evidence.requested = Some(TraceRef::from_event(request));
    }
    for event in &detail.events {
        let Some(payload) = event.get("payload") else {
            continue;
        };
        if payload.get("approval_id").and_then(Value::as_str) != Some(approval.id.as_str()) {
            continue;
        }
        apply_approval_event(&mut evidence, event, payload);
    }
    let receipts = receipts_for(approval, detail);
    evidence.denials = receipts
        .iter()
        .filter(|receipt| receipt.kind == "denial")
        .cloned()
        .collect();
    evidence.executions = receipts
        .into_iter()
        .filter(|receipt| receipt.kind != "denial")
        .collect();
    evidence
}

fn apply_approval_event(evidence: &mut Evidence, event: &Value, payload: &Value) {
    match event.get("type").and_then(Value::as_str) {
        Some("approval.decided") => {
            evidence.decided = Some(TraceRef::from_event(event));
            evidence.decided_by = opt_text(payload, "decided_by");
            evidence.decided_at = opt_text(payload, "decided_at");
            evidence.decision = opt_text(payload, "decision");
            evidence.standing_rule_id = opt_text(payload, "standing_rule_id");
        }
        Some("approval.expired") | Some("approval.withdrawn") => {
            evidence.terminal = Some(TraceRef::from_event(event));
            evidence.terminal_reason = opt_text(payload, "reason");
        }
        _ => {}
    }
}

fn opt_text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn receipts_for(approval: &ApprovalView, detail: &RunDetail) -> Vec<ReceiptView> {
    let receipts = receipts_in(detail);
    let mut selected: Vec<ReceiptView> = receipts
        .iter()
        .filter(|receipt| receipt.approval_id.as_deref() == Some(approval.id.as_str()))
        .cloned()
        .collect();
    for join in &detail.tool_calls {
        let (Some(approval_join), Some(receipt_join)) = (&join.approval, &join.receipt) else {
            continue;
        };
        if approval_join.approval_id != approval.id
            || selected
                .iter()
                .any(|receipt| receipt.receipt_id == receipt_join.receipt_id)
        {
            continue;
        }
        let found = receipts.iter().find(|receipt| {
            receipt.receipt_id == receipt_join.receipt_id
                || (receipt.trace.run_seq == Some(u64::from(receipt_join.run_seq))
                    && receipt.tool_call_id == join.tool_call_id)
        });
        selected.push(match found {
            Some(receipt) => receipt.clone(),
            None => ReceiptView {
                receipt_id: receipt_join.receipt_id.clone(),
                kind: receipt_join.kind.clone(),
                outcome: receipt_join.outcome.clone(),
                source_form: receipt_join.source_form.clone(),
                approval_id: Some(approval.id.clone()),
                tool_call_id: join.tool_call_id.clone(),
                event_type: "tool_calls join".to_string(),
                trace: TraceRef {
                    kind: "tool_calls join".to_string(),
                    run_seq: Some(u64::from(receipt_join.run_seq)),
                    store_seq: None,
                    source: String::new(),
                },
                ..ReceiptView::default()
            },
        });
    }
    selected
}

#[cfg(test)]
mod tests;
