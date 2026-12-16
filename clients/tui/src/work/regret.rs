use crate::work::approval::ApprovalView;
use crate::work::rules::StandingRule;
use crate::work::time::parse_rfc3339_secs;

pub const REGRET_WINDOW_DAYS: i64 = 30;
pub const REGRET_DEFINITION: &str = "Approvals later undone: approved decisions (approve_once or approve_class) in the last 30 days whose recorded undo exists. Today the store's undo signal is revocation of a standing rule created by an approve_class decision (approval.decided.standing_rule_id joined to the standing rule store state revoked). An approve_once execution has no C3 undo record type yet and is not counted. Source: transcript-store approval.decided records plus the S1.6 standing rule store; never prompt count.";

#[derive(Clone, Debug, PartialEq)]
pub struct Regret {
    pub available: bool,
    pub reason: Option<String>,
    pub approved: u64,
    pub undone: u64,
    pub rate: Option<f64>,
    pub label: String,
    pub note: Option<String>,
}

pub fn compute_regret(
    approvals: &[ApprovalView],
    rules: Option<&[StandingRule]>,
    now: i64,
) -> Regret {
    let Some(rules) = rules else {
        return Regret {
            available: false,
            reason: Some("the standing-rule store could not be read".to_string()),
            approved: 0,
            undone: 0,
            rate: None,
            label: "Regret unavailable".to_string(),
            note: None,
        };
    };
    let cutoff = now - REGRET_WINDOW_DAYS * 86_400;
    let mut approved = 0u64;
    let mut undone = 0u64;
    for approval in approvals {
        if !is_approved_decision(approval) {
            continue;
        }
        let Some(seconds) = approval.decided_at.as_deref().and_then(parse_rfc3339_secs) else {
            continue;
        };
        if seconds < cutoff || seconds > now + 300 {
            continue;
        }
        approved += 1;
        if let Some(rule_id) = &approval.standing_rule_id
            && rule_is_revoked(rules, rule_id)
        {
            undone += 1;
        }
    }
    let (rate, label, note) = regret_label(approved, undone);
    Regret {
        available: true,
        reason: None,
        approved,
        undone,
        rate,
        label,
        note,
    }
}

fn is_approved_decision(approval: &ApprovalView) -> bool {
    matches!(
        approval.decision.as_deref(),
        Some("approve_once" | "approve_class")
    )
}

fn rule_is_revoked(rules: &[StandingRule], rule_id: &str) -> bool {
    rules
        .iter()
        .any(|rule| rule.id == rule_id && (rule.state == "revoked" || rule.revoked_at.is_some()))
}

fn regret_label(approved: u64, undone: u64) -> (Option<f64>, String, Option<String>) {
    if approved == 0 {
        return (
            None,
            "No approved decisions in the last 30 days — no regret rate yet".to_string(),
            None,
        );
    }
    let rate = undone as f64 / approved as f64;
    let percent = rate * 100.0;
    let text = if undone == 0 {
        "0%".to_string()
    } else if (percent.fract()).abs() < 0.05 {
        format!("{percent:.0}%")
    } else {
        format!("{percent:.1}%")
    };
    let note = if undone == 0 {
        Some("no undo records yet".to_string())
    } else {
        None
    };
    (
        Some(rate),
        format!("{undone} of {approved} approved decisions later undone ({text})"),
        note,
    )
}

#[cfg(test)]
mod tests;
