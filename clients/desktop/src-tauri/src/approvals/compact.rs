//! Compact cards for settled approvals built from the C1 approval record.
//!
//! The inbox screen can show every settled approval from one list request
//! without fetching a run detail per settled approval; pending approvals and
//! a focused card still use the full detail-backed card.

use serde_json::{Value, json};

use super::{
    batching, consequence, cost, presentation, recommend, records, settings::Settings, what, why,
};

struct Fields {
    class: String,
    tool: String,
    target_kind: String,
    target_value: String,
    command: Option<String>,
    summary: String,
    summary_truncated: bool,
    policy_reason: Option<String>,
    decision_id: Option<String>,
}

impl Fields {
    fn from(approval: &Value) -> Self {
        let nested = |parent: &str, key: &str| {
            records::nested_text(approval, parent, key).unwrap_or_default()
        };
        Self {
            class: nested("action", "class"),
            tool: nested("action", "tool"),
            target_kind: nested("target", "kind"),
            target_value: nested("target", "value"),
            command: records::text(approval, "command"),
            summary: records::text_or(approval, "summary"),
            summary_truncated: approval
                .get("summary_truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            policy_reason: records::text(approval, "policy_reason"),
            decision_id: records::text(approval, "decision_id"),
        }
    }

    fn payload(&self) -> Value {
        json!({
            "action": { "class": self.class, "tool": self.tool },
            "target": { "kind": self.target_kind, "value": self.target_value },
            "command": self.command,
            "summary": self.summary,
            "summary_truncated": self.summary_truncated,
        })
    }
}

fn option_decisions(approval: &Value) -> Vec<String> {
    approval
        .get("options")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|option| {
                    option
                        .get("decision")
                        .and_then(Value::as_str)
                        .or_else(|| option.as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn policy_stub(fields: &Fields) -> Option<Value> {
    let code = fields.policy_reason.as_ref()?;
    Some(json!({
        "decision": "park",
        "reason_code": code,
        "explanation": "recorded on the approval record; policy details stay in the run transcript",
    }))
}

fn cost_summary(approval: &Value) -> cost::CostSummary {
    let money = approval.get("cost_so_far");
    let known = money
        .and_then(|value| value.get("known"))
        .and_then(Value::as_bool)
        == Some(true);
    let amount = money
        .and_then(|value| value.get("amount_usd"))
        .and_then(Value::as_f64);
    if money.is_some() {
        if known && let Some(amount) = amount {
            return cost::CostSummary {
                status: cost::CostStatus::Known,
                amount_usd: Some(amount),
                priced_tokens: 0,
                unpriced_tokens: 0,
                records: 1,
                text: format!("${amount:.8} recorded on the approval request"),
            };
        }
        return cost::CostSummary {
            status: cost::CostStatus::Unknown,
            amount_usd: None,
            priced_tokens: 0,
            unpriced_tokens: 0,
            records: 0,
            text: "Unknown: the approval request carries no priced cost".to_string(),
        };
    }
    cost::CostSummary {
        status: cost::CostStatus::Missing,
        amount_usd: None,
        priced_tokens: 0,
        unpriced_tokens: 0,
        records: 0,
        text: "Not recorded — no cost on the approval request".to_string(),
    }
}

fn identity_json(approval: &Value, fields: &Fields, state: &str) -> Value {
    let id = approval
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let run_id = approval
        .get("run_id")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let backend = approval
        .pointer("/source/backend")
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "id": id,
        "run_id": run_id,
        "state": state,
        "decidable": state == "pending",
        "decision": approval.get("decision").cloned().unwrap_or(Value::Null),
        "decided_at": approval.get("decided_at").cloned().unwrap_or(Value::Null),
        "standing_rule_id": approval.get("standing_rule_id").cloned().unwrap_or(Value::Null),
        "requested_at": approval.get("requested_at").cloned().unwrap_or(Value::Null),
        "expires_at": approval.get("expires_at").cloned().unwrap_or(Value::Null),
        "action_class": fields.class,
        "action_tool": fields.tool,
        "target_kind": fields.target_kind,
        "target_value": fields.target_value,
        "command": fields.command,
        "summary": fields.summary,
        "summary_truncated": fields.summary_truncated,
        "policy_reason": fields.policy_reason,
        "decision_id": fields.decision_id,
        "prompt": Value::Null,
        "bot_id": Value::Null,
        "model": Value::Null,
        "provider": Value::Null,
        "backend": backend,
        "kind": approval.get("kind").cloned().unwrap_or(Value::Null),
        "computer": approval.get("computer").cloned().unwrap_or(Value::Null),
    })
}

fn trace_json() -> Value {
    json!({
        "approval_request": Value::Null,
        "policy_decision": Value::Null,
        "tool_proposed": Value::Null,
        "run_started": Value::Null,
        "state_record": Value::Null,
        "budget_ticks": [],
    })
}

/// Builds a card-like view for a settled approval using only its C1 record.
pub fn build(approval: &Value, settings: &Settings) -> Value {
    let fields = Fields::from(approval);
    let options = option_decisions(approval);
    let policy = policy_stub(&fields);
    let state = approval
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("pending");
    let cost = cost_summary(approval);
    let payload = fields.payload();
    let what = what::build(&what::Proposal {
        request_payload: &payload,
        tool_proposed: None,
        run_started: None,
    });
    let consequence = consequence::build(&consequence::Facts {
        class: &fields.class,
        tool: &fields.tool,
        target_kind: &fields.target_kind,
        target_value: &fields.target_value,
        command: fields.command.as_deref(),
        summary: &fields.summary,
        options: &options,
        options_present: approval.get("options").is_some(),
    });
    let sensitive = what.get("sensitive").cloned().unwrap_or(Value::Null);
    let risk = presentation::risk_json(&fields.class);
    let scope = presentation::scope_text(
        &fields.target_kind,
        &fields.target_value,
        fields.command.as_deref(),
    );
    let interpretation = json!({
        "what": what,
        "why": why::build(policy.as_ref(), fields.policy_reason.as_deref(), fields.decision_id.as_deref(), None),
        "consequence": consequence,
        "cost": cost.to_json(),
        "recommendation": recommend::recommend(policy.as_ref(), &fields.class, &options, &cost),
        "batching": batching::build_batching(&fields.class, policy.as_ref(), settings),
        "risk": risk,
        "scope": scope,
        "sensitive": sensitive,
        "trace": trace_json(),
    });
    let mut card = identity_json(approval, &fields, state);
    if let (Some(target), Some(source)) = (card.as_object_mut(), interpretation.as_object()) {
        target.extend(source.clone());
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settled_card_keeps_state_decision_and_policy_fields_from_the_record() {
        let approval = json!({
            "id": "approval-1",
            "run_id": "run-1",
            "state": "approved",
            "decision": "approve_class",
            "decided_at": "2026-12-17T10:00:00Z",
            "standing_rule_id": "rule-1",
            "requested_at": "2026-12-17T09:59:00Z",
            "expires_at": "2026-12-17T10:09:00Z",
            "action": { "class": "write", "tool": "write_file" },
            "target": { "kind": "path", "value": "notes/todo.md" },
            "command": null,
            "summary": "path: notes/todo.md",
            "summary_truncated": false,
            "cost_so_far": { "known": true, "amount_usd": 0.0001, "basis": "hutch_computed" },
            "source": { "backend": "zeroclaw" },
            "options": [
                { "decision": "approve_once", "label": "Approve once" },
                { "decision": "approve_class", "label": "Always allow this class" },
                { "decision": "deny", "label": "Deny" }
            ],
            "policy_reason": "park_new_consequential_action",
            "decision_id": "policy-decision-1"
        });
        let card = build(&approval, &Settings::default());
        assert_eq!(card["state"], "approved");
        assert_eq!(card["decision"], "approve_class");
        assert_eq!(card["standing_rule_id"], "rule-1");
        assert_eq!(card["why"]["reason_code"], "park_new_consequential_action");
        assert_eq!(card["batching"]["batched"], true);
        assert_eq!(card["cost"]["status"], "known");
        assert_eq!(card["recommendation"]["supported"], true);
        assert_eq!(card["what"]["tool"], "write_file");
    }
}
