use super::*;
use crate::work::rules::RuleScope;
use crate::work::time::parse_rfc3339_secs;

fn approval(id: &str, decision: &str, rule_id: Option<&str>) -> ApprovalView {
    ApprovalView {
        id: id.into(),
        decision: Some(decision.into()),
        decided_at: Some("2026-12-15T11:00:00.000Z".into()),
        standing_rule_id: rule_id.map(str::to_string),
        ..ApprovalView::default()
    }
}

#[test]
fn regret_counts_approved_decisions_and_revoked_rules_in_the_window() {
    let now = parse_rfc3339_secs("2026-12-15T12:00:00.000Z").expect("now");
    let rules = vec![StandingRule {
        id: "rule-1".into(),
        action_class: "write".into(),
        scope: RuleScope {
            kind: "action_class".into(),
            value: "write".into(),
        },
        state: "revoked".into(),
        revoked_at: Some("2026-12-15T11:30:00.000Z".into()),
        ..StandingRule::default()
    }];
    let approvals = [
        approval("a1", "approve_once", None),
        approval("a2", "approve_class", Some("rule-1")),
        approval("a3", "deny", None),
    ];
    let regret = compute_regret(&approvals, Some(&rules), now);
    assert!(regret.available);
    assert_eq!(regret.approved, 2);
    assert_eq!(regret.undone, 1);
    assert_eq!(regret.label, "1 of 2 approved decisions later undone (50%)");
    let none = compute_regret(&[], Some(&rules), now);
    assert!(none.label.contains("no regret rate yet"));
    assert!(!compute_regret(&[], None, now).available);
}

#[test]
fn decisions_outside_the_window_are_not_counted() {
    let now = parse_rfc3339_secs("2026-12-15T12:00:00.000Z").expect("now");
    let old = ApprovalView {
        id: "old".into(),
        decision: Some("approve_once".into()),
        decided_at: Some("2026-10-01T00:00:00.000Z".into()),
        ..ApprovalView::default()
    };
    let regret = compute_regret(&[old], Some(&[]), now);
    assert_eq!(regret.approved, 0);
}
