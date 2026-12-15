use serde_json::{Value, json};

use super::records;

pub fn build(
    policy: Option<&Value>,
    policy_reason: Option<&str>,
    decision_id: Option<&str>,
    policy_event: Option<&Value>,
) -> Value {
    let reason_code = policy
        .and_then(|decision| records::text(decision, "reason_code"))
        .or_else(|| policy_reason.map(str::to_string));
    let explanation = policy.and_then(|decision| records::text(decision, "explanation"));
    let matched_rule = policy
        .and_then(|decision| decision.get("matched_rule"))
        .cloned()
        .unwrap_or(Value::Null);
    let effective_profile = policy
        .and_then(|decision| decision.get("effective_profile"))
        .cloned()
        .unwrap_or(Value::Null);
    let (text, missing) = why_text(reason_code.as_deref(), explanation.as_deref(), policy);
    json!({
        "reason_code": reason_code,
        "explanation": explanation,
        "matched_rule": matched_rule,
        "effective_profile": effective_profile,
        "text": text,
        "missing": missing,
        "policy_decision_id": policy
            .and_then(|decision| records::text(decision, "decision_id"))
            .or_else(|| decision_id.map(str::to_string)),
        "source_record": policy_event.map(records::trace_ref).unwrap_or(Value::Null),
    })
}

fn why_text(
    reason_code: Option<&str>,
    explanation: Option<&str>,
    policy: Option<&Value>,
) -> (String, bool) {
    let Some(code) = reason_code else {
        return (
            "Not recorded in the store: no policy_reason or policy.decision record.".to_string(),
            true,
        );
    };
    let Some(explanation) = explanation.filter(|text| !text.is_empty()) else {
        return (
            format!("{code} — no explanation recorded in the policy record."),
            false,
        );
    };
    let rule = policy
        .and_then(|decision| decision.get("matched_rule"))
        .map(rule_label)
        .unwrap_or_else(|| "no matched rule".to_string());
    (
        format!("{code} — {explanation} (matched rule: {rule})."),
        false,
    )
}

fn rule_label(rule: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(kind) = rule.get("kind").and_then(Value::as_str) {
        parts.push(kind.to_string());
    }
    if let Some(id) = rule.get("id").and_then(Value::as_str) {
        parts.push(id.to_string());
    }
    if let Some(scope) = rule.get("scope").filter(|item| !item.is_null()) {
        let kind = scope.get("kind").and_then(Value::as_str).unwrap_or("");
        let value = scope.get("value").and_then(Value::as_str).unwrap_or("");
        parts.push(format!("{kind}={value}"));
    }
    if parts.is_empty() {
        "unrecorded".to_string()
    } else {
        parts.join(" ")
    }
}
