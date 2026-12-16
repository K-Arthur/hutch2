use serde_json::{Value, json};

use super::consequence::{self, Facts};
use super::cost::{CostStatus, CostSummary};
use super::recommend;
use super::what;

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
        let text = |parent: &str, key: &str| {
            approval
                .get(parent)
                .and_then(|value| value.get(key))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        Self {
            class: text("action", "class"),
            tool: text("action", "tool"),
            target_kind: text("target", "kind"),
            target_value: text("target", "value"),
            command: approval
                .get("command")
                .and_then(Value::as_str)
                .map(str::to_string),
            summary: approval
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            summary_truncated: approval
                .get("summary_truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            policy_reason: approval
                .get("policy_reason")
                .and_then(Value::as_str)
                .map(str::to_string),
            decision_id: approval
                .get("decision_id")
                .and_then(Value::as_str)
                .map(str::to_string),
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

fn cost_summary(detail: Option<&Value>) -> CostSummary {
    let cost = detail
        .and_then(|value| value.get("run"))
        .and_then(|run| run.get("cost"));
    if let Some(cost) = cost {
        let known = cost.get("known").and_then(Value::as_bool) == Some(true);
        let amount = cost.get("amount_usd").and_then(Value::as_f64);
        if known && let Some(amount) = amount {
            return CostSummary {
                status: CostStatus::Known,
                amount_usd: Some(amount),
                priced_tokens: 0,
                unpriced_tokens: 0,
                records: 1,
                text: format!("${:.8} from budget ticks (cost only; no content)", amount),
            };
        }
        return CostSummary {
            status: CostStatus::Unknown,
            amount_usd: None,
            priced_tokens: 0,
            unpriced_tokens: 0,
            records: 0,
            text: "Unknown: no priced budget tick yet, which is not zero".to_string(),
        };
    }
    CostSummary {
        status: CostStatus::Missing,
        amount_usd: None,
        priced_tokens: 0,
        unpriced_tokens: 0,
        records: 0,
        text: "Not recorded: no cost record for this private run yet (not zero)".to_string(),
    }
}

fn why_json(fields: &Fields) -> Value {
    let (text, missing) = match &fields.policy_reason {
        Some(code) => (
            format!(
                "{code}: private run; policy ran in full in memory and no explanation record was saved."
            ),
            false,
        ),
        None => (
            "Not recorded: this private approval carries no policy reason.".to_string(),
            true,
        ),
    };
    json!({
        "reason_code": fields.policy_reason,
        "explanation": Value::Null,
        "matched_rule": Value::Null,
        "effective_profile": Value::Null,
        "text": text,
        "missing": missing,
        "policy_decision_id": fields.decision_id,
        "source_record": Value::Null,
    })
}

fn consequence_json(fields: &Fields, options: &[String]) -> Value {
    let facts = Facts {
        class: &fields.class,
        tool: &fields.tool,
        target_kind: &fields.target_kind,
        target_value: &fields.target_value,
        command: fields.command.as_deref(),
        summary: &fields.summary,
        options,
        options_present: true,
    };
    let mut value = consequence::build(&facts);
    let once = value
        .get("once")
        .and_then(Value::as_str)
        .unwrap_or("Approve once.")
        .to_string();
    let refusal = "Approve class is refused in a private chat: private_approval_class_not_supported. A standing rule would outlive the run; approve once or deny.";
    if let Some(map) = value.as_object_mut() {
        map.insert("supports_class".to_string(), json!(false));
        map.insert("barred".to_string(), json!(true));
        map.insert(
            "refusal_code".to_string(),
            json!("private_approval_class_not_supported"),
        );
        map.insert("class".to_string(), json!(refusal));
        map.insert("text".to_string(), json!(format!("{once} {refusal}")));
        map.insert("missing".to_string(), json!(false));
    }
    value
}

fn recommendation_json(fields: &Fields, options: &[String], cost: &CostSummary) -> Value {
    let policy = fields.policy_reason.as_ref().map(|code| {
        json!({
            "decision": "park",
            "reason_code": code,
            "explanation": "private run; the policy decision is held in memory only",
        })
    });
    let mut rec = recommend::recommend(policy.as_ref(), &fields.class, options, cost);
    let note = "Approve class is refused in a private chat because a standing rule would outlive the run (private_approval_class_not_supported);";
    if rec.get("decision").and_then(Value::as_str) == Some("approve_class") {
        let reason = format!(
            "{note} Hutch recommends approve once for this action only. Cost so far: {}.",
            cost.text
        );
        return json!({
            "decision": "approve_once",
            "label": "Approve once",
            "supported": true,
            "reason": reason,
            "text": format!("Hutch recommends Approve once: {reason}"),
        });
    }
    if rec.get("supported").and_then(Value::as_bool) == Some(true)
        && let Some(reason) = rec
            .get("reason")
            .and_then(Value::as_str)
            .map(str::to_string)
        && let Some(map) = rec.as_object_mut()
    {
        let label = map
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("a decision")
            .to_string();
        let updated = format!("{note} {reason}");
        map.insert("reason".to_string(), json!(updated));
        map.insert(
            "text".to_string(),
            json!(format!("Hutch recommends {label}: {updated}")),
        );
    }
    rec
}

fn batching_json() -> Value {
    json!({
        "low_risk": false,
        "batched": false,
        "text": "Interrupts now in the private chat",
        "reason": "a private approval stays in this private chat and never enters the morning brief or Feed",
        "setting": false,
    })
}

fn what_json(fields: &Fields, state: &str) -> Value {
    if state != "pending" && fields.target_value.is_empty() && fields.summary.is_empty() {
        return json!({
            "title": format!("Private approval {state}"),
            "text": "Approval content is dropped after a private decision; only the decision state remains.",
            "phrase": "",
            "summary": "",
            "summary_truncated": false,
            "tool": fields.tool,
            "target_kind": fields.target_kind,
            "target_value": "",
            "command": Value::Null,
            "raw_input": Value::Null,
            "prompt": Value::Null,
            "preview": "No content is kept for a decided private approval.",
            "missing": true,
            "source": "private live memory",
        });
    }
    let payload = fields.payload();
    let mut what = what::build(&what::Proposal {
        request_payload: &payload,
        tool_proposed: None,
        run_started: None,
    });
    if let Some(map) = what.as_object_mut() {
        map.insert(
            "source".to_string(),
            json!("private approval (held in memory only; never stored)"),
        );
    }
    what
}

fn run_field(detail: Option<&Value>, key: &str) -> Value {
    detail
        .and_then(|value| value.get("run"))
        .and_then(|run| run.get(key))
        .cloned()
        .unwrap_or(Value::Null)
}

fn identity_json(approval: &Value, detail: Option<&Value>, fields: &Fields, state: &str) -> Value {
    let id = approval
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let run_id = approval
        .get("run_id")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    json!({
        "id": id,
        "run_id": run_id,
        "private": true,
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
        "bot_id": run_field(detail, "bot_id"),
        "model": run_field(detail, "model"),
        "provider": run_field(detail, "provider"),
        "backend": run_field(detail, "backend"),
    })
}

fn trace_json() -> Value {
    json!({
        "private": true,
        "memory_only": true,
        "approval_request": Value::Null,
        "policy_decision": Value::Null,
        "tool_proposed": Value::Null,
        "run_started": Value::Null,
        "state_record": Value::Null,
        "budget_ticks": [],
    })
}

/// Builds a card for a private approval from the C1 approval in memory and
/// the live run view, never from transcript records (none exist).
pub fn build(approval: &Value, detail: Option<&Value>) -> Value {
    let fields = Fields::from(approval);
    let options = option_decisions(approval);
    let state = approval
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("pending");
    let cost = cost_summary(detail);
    let interpretation = json!({
        "what": what_json(&fields, state),
        "why": why_json(&fields),
        "consequence": consequence_json(&fields, &options),
        "cost": cost.to_json(),
        "recommendation": recommendation_json(&fields, &options, &cost),
        "batching": batching_json(),
        "trace": trace_json(),
    });
    let mut card = identity_json(approval, detail, &fields, state);
    if let (Some(target), Some(source)) = (card.as_object_mut(), interpretation.as_object()) {
        target.extend(source.clone());
    }
    card
}
