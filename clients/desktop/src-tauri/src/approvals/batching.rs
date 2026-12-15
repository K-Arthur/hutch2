use serde_json::{Value, json};

use super::recommend;
use super::records;
use super::settings::Settings;

pub fn build_batching(class: &str, policy: Option<&Value>, settings: &Settings) -> Value {
    let reason = policy.and_then(|decision| records::text(decision, "reason_code"));
    let park = policy
        .and_then(|decision| decision.get("decision"))
        .and_then(Value::as_str)
        == Some("park");
    let excluded = matches!(
        reason.as_deref(),
        Some("park_cost_unknown" | "park_policy_unavailable" | "park_intent_mismatch")
    );
    let low_risk = park && !excluded && recommend::is_low_risk_class(class);
    let batched = low_risk && settings.batch_low_risk;
    let (text, why) = if batched {
        (
            "Batched for the morning brief",
            format!(
                "{class} is in the low-risk set and policy could check cost, availability and intent"
            ),
        )
    } else if low_risk {
        (
            "Low-risk, batching is off — interrupts now",
            format!("{class} is in the low-risk set, but the batching setting is off"),
        )
    } else if !park {
        (
            "Interrupts now — not in the low-risk set",
            "the store records no park decision to classify".to_string(),
        )
    } else if excluded {
        (
            "Interrupts now — not in the low-risk set",
            "the policy could not check cost, availability or intent".to_string(),
        )
    } else {
        (
            "Interrupts now — not in the low-risk set",
            format!("{class} is not in the low-risk set (read, write, network)"),
        )
    };
    json!({
        "low_risk": low_risk,
        "batched": batched,
        "text": text,
        "reason": why,
        "setting": settings.batch_low_risk,
    })
}

pub fn build_trace(
    request: &Value,
    policy: Option<&Value>,
    tool: Option<&Value>,
    run_started: Option<&Value>,
    state: Option<&Value>,
    detail: &Value,
) -> Value {
    let ticks: Vec<Value> = records::events(detail)
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some("budget.tick"))
        .map(records::trace_ref)
        .collect();
    json!({
        "approval_request": records::trace_ref(request),
        "policy_decision": policy.map(records::trace_ref).unwrap_or(Value::Null),
        "tool_proposed": tool.map(records::trace_ref).unwrap_or(Value::Null),
        "run_started": run_started.map(records::trace_ref).unwrap_or(Value::Null),
        "state_record": state.map(records::trace_ref).unwrap_or(Value::Null),
        "budget_ticks": ticks,
    })
}

pub fn settled_reason(record: Option<&Value>) -> Value {
    let Some(record) = record else {
        return Value::Null;
    };
    let payload = record.get("payload").unwrap_or(&Value::Null);
    payload
        .get("reason")
        .or_else(|| payload.get("decision"))
        .cloned()
        .unwrap_or(Value::Null)
}
