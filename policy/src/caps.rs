use crate::input::CheckInput;
use crate::model::{
    ActionClass, Decision, MatchedRule, MatchedRuleKind, Money, ReasonCode, Scope, ScopeKind,
};

pub(crate) fn apply_caps(
    input: &CheckInput<'_>,
    outcome: crate::outcome::Outcome,
) -> crate::outcome::Outcome {
    use crate::outcome::park;
    let class = input.request.action.class;
    if outcome.decision == Decision::Deny
        || !class.is_consequential()
        || !input.config.caps.any_for(class)
    {
        return outcome;
    }
    let Some(amount) = action_amount(input) else {
        return park(
            ReasonCode::ParkCostUnknown,
            cap_rule("action_amount", class),
            "the action amount is unknown; it cannot be admitted against a cap",
        );
    };
    for (name, cap, spend) in cap_checks(input, class) {
        if let Some(result) = cap_outcome(name, cap, spend, amount, class) {
            return result;
        }
    }
    outcome
}

fn action_amount(input: &CheckInput<'_>) -> Option<i64> {
    match input.request.action.amount {
        None => Some(0),
        Some(amount) => amount.pico(),
    }
}

type CapSpec = (&'static str, Option<f64>, Option<Money>);

fn cap_checks(input: &CheckInput<'_>, class: ActionClass) -> [CapSpec; 3] {
    [
        (
            "per_run_usd",
            input.config.caps.per_run_usd,
            Some(input.request.context.cost_so_far),
        ),
        (
            "per_day_usd",
            input.config.caps.per_day_usd,
            Some(input.spend.day),
        ),
        (
            "per_action_class_usd",
            input.config.caps.for_class(class),
            input.spend.class(class),
        ),
    ]
}

fn cap_outcome(
    name: &str,
    cap: Option<f64>,
    spend: Option<Money>,
    amount: i64,
    class: ActionClass,
) -> Option<crate::outcome::Outcome> {
    use crate::outcome::{deny, park};
    let cap = cap?;
    let Some(spend) = spend else {
        return Some(park(
            ReasonCode::ParkCostUnknown,
            cap_rule(name, class),
            format!("{name} cannot be evaluated: the spend figure is unknown"),
        ));
    };
    match cap_check(spend, amount, cap) {
        CapCheck::Unknown => Some(park(
            ReasonCode::ParkCostUnknown,
            cap_rule(name, class),
            format!("{name} cannot be evaluated: the spend figure is unknown"),
        )),
        CapCheck::Exceeded(projected) => Some(deny(
            ReasonCode::DeniedCapExceeded,
            cap_rule(name, class),
            format!(
                "{name} cap {cap} USD would be exceeded by a projected {} USD",
                crate::model::pico_to_usd(projected)
            ),
        )),
        CapCheck::Ok => None,
    }
}

enum CapCheck {
    Ok,
    Unknown,
    Exceeded(i64),
}

fn cap_check(spend: Money, amount_pico: i64, cap_usd: f64) -> CapCheck {
    let Some(spent) = spend.pico() else {
        return CapCheck::Unknown;
    };
    let cap = (cap_usd * 1_000_000_000_000.0).round() as i64;
    let projected = spent.saturating_add(amount_pico);
    if projected > cap {
        CapCheck::Exceeded(projected)
    } else {
        CapCheck::Ok
    }
}

fn cap_rule(name: &str, class: ActionClass) -> MatchedRule {
    MatchedRule::new(MatchedRuleKind::Cap)
        .with_id(name)
        .with_scope(Scope {
            kind: ScopeKind::ActionClass,
            value: class.as_str().to_string(),
        })
}
