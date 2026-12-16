use super::*;
use serde_json::json;

fn approval(class: &str, options: &[&str]) -> ApprovalView {
    let options: Vec<ApprovalOption> = options
        .iter()
        .map(|decision| ApprovalOption {
            decision: decision.to_string(),
            label: decision.to_string(),
        })
        .collect();
    ApprovalView {
        id: "a-1".into(),
        run_id: "run-1".into(),
        state: "pending".into(),
        action: ApprovalAction {
            class: class.into(),
            tool: "tool".into(),
        },
        target: ApprovalTarget {
            kind: "path".into(),
            value: "notes.txt".into(),
            display: None,
        },
        options,
        requested_at: "2026-12-15T12:00:00.000Z".into(),
        expires_at: "2026-12-15T12:04:32.000Z".into(),
        ..ApprovalView::default()
    }
}

#[test]
fn approve_class_is_never_offered_for_barred_classes_or_sends() {
    for class in ["pay", "sign", "delete", "send"] {
        let view = approval(class, &["approve_once", "approve_class", "deny"]);
        assert!(!view.approve_class_offered(), "{class}");
        assert!(view.barred_refusal().is_some(), "{class}");
    }
    let view = approval("write", &["approve_once", "approve_class", "deny"]);
    assert!(view.approve_class_offered());
    assert!(view.barred_refusal().is_none());
}

#[test]
fn decision_body_sends_an_explicit_standing_rule_for_approve_class() {
    let view = approval("write", &["approve_class"]);
    let body = decision_body(&view, "approve_class");
    let rule = body.get("standing_rule").expect("rule");
    assert_eq!(
        rule.get("action_class").and_then(Value::as_str),
        Some("write")
    );
    assert_eq!(
        rule.get("scope_kind").and_then(Value::as_str),
        Some("action_class")
    );
    assert_eq!(rule.get("max_uses").and_then(Value::as_u64), Some(100));
    assert!(rule.get("expires_at").and_then(Value::as_str).is_some());
    assert_eq!(decision_body(&view, "deny"), json!({"decision": "deny"}));
}

#[test]
fn unknown_cost_is_shown_unknown_never_zero() {
    let mut view = approval("read", &["approve_once"]);
    view.cost_so_far = Cost {
        known: false,
        amount_usd: None,
        basis: Some("unknown".into()),
    };
    assert_eq!(view.cost_text(), "unknown");
    view.cost_so_far.known = true;
    view.cost_so_far.amount_usd = Some(0.0031);
    assert_eq!(view.cost_text(), "$0.0031");
}

#[test]
fn policy_view_reads_the_decision_payload() {
    let payload = json!({
        "decision": {
            "decision_id": "policy-decision-1",
            "decision": "park",
            "reason_code": "park_new_consequential_action",
            "explanation": "write needs a person",
            "matched_rule": {"kind": "permission_profile", "id": "default"}
        },
        "approval_id": "a-1"
    });
    let view = PolicyView::from_payload(&payload).expect("policy");
    assert_eq!(view.reason_code, "park_new_consequential_action");
    assert_eq!(view.matched_rule, "permission_profile default");
}
