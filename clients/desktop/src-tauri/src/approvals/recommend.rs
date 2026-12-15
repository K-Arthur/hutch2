use serde_json::{Value, json};

use super::cost::{CostStatus, CostSummary};

struct Context<'a> {
    class: &'a str,
    options: &'a [String],
    cost: &'a CostSummary,
    explanation: String,
}

pub fn is_low_risk_class(class: &str) -> bool {
    matches!(class, "read" | "write" | "network")
}

pub fn recommend(
    policy: Option<&Value>,
    class: &str,
    options: &[String],
    cost: &CostSummary,
) -> Value {
    let Some(policy) = policy else {
        return unsupported(
            "The store records no policy decision for this approval, so Hutch has no recommendation.",
        );
    };
    if policy.get("decision").and_then(Value::as_str) != Some("park") {
        return unsupported("The policy record does not describe a park decision.");
    }
    let Some(code) = policy.get("reason_code").and_then(Value::as_str) else {
        return unsupported("The policy record carries no reason code.");
    };
    let explanation = policy
        .get("explanation")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or("no explanation recorded");
    let context = Context {
        class,
        options,
        cost,
        explanation: explanation.to_string(),
    };
    recommendation_for(code, policy, &context)
}

fn recommendation_for(code: &str, policy: &Value, context: &Context<'_>) -> Value {
    match code {
        "park_policy_unavailable" => deny(
            "park_policy_unavailable",
            format!(
                "The policy record could not evaluate this {} action: {}. Hutch recommends deny (fail closed). Cost so far: {}.",
                context.class, context.explanation, context.cost.text
            ),
        ),
        "park_cost_unknown" => deny(
            "park_cost_unknown",
            format!(
                "The policy record parked this {} action because cost cannot be checked: {}. Hutch recommends deny rather than approving spend it cannot bound. Cost so far: {}.",
                context.class, context.explanation, context.cost.text
            ),
        ),
        "park_intent_mismatch" => deny(
            "park_intent_mismatch",
            format!(
                "The policy record parked this {} action for an intent mismatch: {}. Hutch recommends deny until the intent check clears it. Cost so far: {}.",
                context.class, context.explanation, context.cost.text
            ),
        ),
        "park_scope_mismatch" | "park_outside_standing_scope" => approve_once(format!(
            "{} does not cover this {} action ({}). Hutch recommends approve once for this occurrence without widening the standing rule. Cost so far: {}.",
            rule_name(policy),
            context.class,
            context.explanation,
            context.cost.text
        )),
        "park_requires_user_choice" => approve_once(format!(
            "The permission profile requires a person for this {} action ({}); a standing rule cannot bypass that. Hutch recommends approve once. Cost so far: {}.",
            context.class, context.explanation, context.cost.text
        )),
        "park_new_consequential_action" => new_consequential(policy, context),
        _ => unsupported(format!(
            "The policy reason {code} is not a park reason this build can recommend on."
        )),
    }
}

fn new_consequential(policy: &Value, context: &Context<'_>) -> Value {
    let barred = matches!(context.class, "pay" | "sign" | "delete");
    let is_send = context.class == "send";
    let standing_allowed = !barred
        && !is_send
        && context
            .options
            .iter()
            .any(|option| option == "approve_class");
    if barred {
        return approve_once(format!(
            "No standing rule may authorise {} ({}); Hutch recommends approve once for this action only. Cost so far: {}.",
            context.class, context.explanation, context.cost.text
        ));
    }
    if is_send {
        return approve_once(format!(
            "No standing rule may authorise a new send ({}); Hutch recommends approve once for this send only. Cost so far: {}.",
            context.explanation, context.cost.text
        ));
    }
    if !standing_allowed {
        return approve_once(format!(
            "The policy record does not offer a standing rule for this {} action ({}); Hutch recommends approve once. Cost so far: {}.",
            context.class, context.explanation, context.cost.text
        ));
    }
    if is_low_risk_class(context.class) && context.cost.status == CostStatus::Known {
        return approve_class(format!(
            "No standing rule matches this low-risk {} action ({}); a class rule is permitted and the cost so far is known ({}), so Hutch recommends approve class. Raw rule: {}.",
            context.class,
            context.explanation,
            context.cost.text,
            rule_name(policy)
        ));
    }
    if !is_low_risk_class(context.class) {
        return approve_once(format!(
            "No standing rule matches this {} action ({}); {} is not in the low-risk set, so Hutch recommends approve once rather than a standing rule. Cost so far: {}.",
            context.class, context.explanation, context.class, context.cost.text
        ));
    }
    approve_once(format!(
        "No standing rule matches this low-risk {} action ({}), but the cost so far is unknown ({}), so Hutch recommends approve once rather than a standing rule.",
        context.class, context.explanation, context.cost.text
    ))
}

fn rule_name(policy: &Value) -> String {
    let Some(rule) = policy.get("matched_rule") else {
        return "The matched standing rule".to_string();
    };
    let kind = rule.get("kind").and_then(Value::as_str).unwrap_or("rule");
    let id = rule.get("id").and_then(Value::as_str);
    match (kind, id) {
        ("standing_rule", Some(id)) => format!("Standing rule {id}"),
        ("permission_profile", Some(id)) => format!("Permission profile {id}"),
        ("allowlist", Some(id)) => format!("Allowlist rule {id}"),
        ("cap", Some(id)) => format!("Cap {id}"),
        ("barred_class", Some(id)) => format!("Barred-class rule {id}"),
        ("standing_rule", None) => "The matched standing rule".to_string(),
        _ => "The matched policy rule".to_string(),
    }
}

fn approve_once(reason: String) -> Value {
    supported("approve_once", "Approve once", reason)
}

fn approve_class(reason: String) -> Value {
    supported("approve_class", "Approve class", reason)
}

fn deny(code: &str, reason: String) -> Value {
    supported(
        "deny",
        "Deny",
        format!("Policy reason recorded: {code}. {reason}"),
    )
}

fn supported(decision: &str, label: &str, reason: String) -> Value {
    json!({
        "decision": decision,
        "label": label,
        "supported": true,
        "reason": reason,
        "text": format!("Hutch recommends {label}: {reason}"),
    })
}

fn unsupported(reason: impl Into<String>) -> Value {
    let reason = reason.into();
    json!({
        "decision": Value::Null,
        "label": "No recommendation",
        "supported": false,
        "reason": reason,
        "text": format!("No recommendation: {reason}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cost(status: CostStatus) -> CostSummary {
        CostSummary {
            status,
            amount_usd: (status == CostStatus::Known).then_some(0.0001),
            priced_tokens: 10,
            unpriced_tokens: 0,
            records: 1,
            text: match status {
                CostStatus::Known => "$0.00010000 from 1 cost record".to_string(),
                CostStatus::Unknown => "Unknown — 10 unpriced tokens".to_string(),
                CostStatus::Missing => "Not recorded".to_string(),
            },
        }
    }

    fn policy(code: &str) -> Value {
        json!({
            "decision": "park",
            "reason_code": code,
            "explanation": "the record explains it",
            "matched_rule": {"kind": "standing_rule", "id": "rule-1"}
        })
    }

    fn options(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn no_policy_record_means_no_recommendation() {
        let rec = recommend(
            None,
            "write",
            &options(&["approve_once", "deny"]),
            &cost(CostStatus::Known),
        );
        assert_eq!(rec.get("decision"), Some(&Value::Null));
        assert_eq!(rec.get("supported").and_then(Value::as_bool), Some(false));
    }

    #[test]
    fn unknown_and_unavailable_reasons_deny() {
        for code in [
            "park_cost_unknown",
            "park_policy_unavailable",
            "park_intent_mismatch",
        ] {
            let rec = recommend(
                Some(&policy(code)),
                "write",
                &options(&["approve_once", "approve_class", "deny"]),
                &cost(CostStatus::Unknown),
            );
            assert_eq!(
                rec.get("decision").and_then(Value::as_str),
                Some("deny"),
                "{code}"
            );
        }
    }

    #[test]
    fn a_low_risk_known_cost_new_action_recommends_approve_class() {
        let rec = recommend(
            Some(&policy("park_new_consequential_action")),
            "write",
            &options(&["approve_once", "approve_class", "deny"]),
            &cost(CostStatus::Known),
        );
        assert_eq!(
            rec.get("decision").and_then(Value::as_str),
            Some("approve_class")
        );
    }

    #[test]
    fn unknown_cost_keeps_the_new_action_to_approve_once() {
        let rec = recommend(
            Some(&policy("park_new_consequential_action")),
            "write",
            &options(&["approve_once", "approve_class", "deny"]),
            &cost(CostStatus::Missing),
        );
        assert_eq!(
            rec.get("decision").and_then(Value::as_str),
            Some("approve_once")
        );
        assert!(
            rec.get("reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .contains("unknown")
        );
    }

    #[test]
    fn barred_and_send_classes_recommend_approve_once() {
        for class in ["delete", "pay", "send"] {
            let rec = recommend(
                Some(&policy("park_new_consequential_action")),
                class,
                &options(&["approve_once", "deny"]),
                &cost(CostStatus::Known),
            );
            assert_eq!(
                rec.get("decision").and_then(Value::as_str),
                Some("approve_once"),
                "{class}"
            );
        }
    }

    #[test]
    fn scope_mismatch_does_not_widen_the_rule() {
        let rec = recommend(
            Some(&policy("park_scope_mismatch")),
            "network",
            &options(&["approve_once", "approve_class", "deny"]),
            &cost(CostStatus::Known),
        );
        assert_eq!(
            rec.get("decision").and_then(Value::as_str),
            Some("approve_once")
        );
        assert!(
            rec.get("reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .contains("rule-1")
        );
    }
}
