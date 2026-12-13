use crate::input::CheckInput;
use crate::matching::{path_within, target_host};
use crate::model::{ActionClass, Decision, MatchedRule, MatchedRuleKind, ReasonCode, ScopeKind};
use crate::outcome::{Outcome, allow, deny, park};
use crate::standing::{RuleLookup, RuleState, StandingRule};
use crate::targets::{
    command_outcome, domain_outcome, path_outcome, pay_outcome, read_outcome, scoped_outcome,
    send_outcome,
};

pub(crate) enum RuleAssessment<'a> {
    NotRequested,
    Allows(&'a StandingRule),
    Mismatch(&'a StandingRule),
    Deny(ReasonCode, String),
}

pub(crate) fn assess_rule<'a>(input: &'a CheckInput<'_>) -> RuleAssessment<'a> {
    let rule = match &input.standing_rule {
        RuleLookup::NotRequested => return RuleAssessment::NotRequested,
        RuleLookup::Missing => {
            return RuleAssessment::Deny(
                ReasonCode::DeniedPolicyUnavailable,
                "the referenced standing rule was not found".to_string(),
            );
        }
        RuleLookup::Found(rule) => rule,
    };
    match rule.effective_state(input.now) {
        RuleState::Active => {}
        RuleState::Revoked => {
            return RuleAssessment::Deny(
                ReasonCode::DeniedStandingRuleRevoked,
                format!("standing rule {} was revoked", rule.id),
            );
        }
        RuleState::Expired => {
            return RuleAssessment::Deny(
                ReasonCode::DeniedStandingRuleExpired,
                format!("standing rule {} expired at {}", rule.id, rule.expires_at),
            );
        }
        RuleState::Exhausted => {
            return RuleAssessment::Deny(
                ReasonCode::DeniedStandingRuleExhausted,
                format!("standing rule {} used all {} uses", rule.id, rule.max_uses),
            );
        }
    }
    if rule.action_class != input.request.action.class {
        return RuleAssessment::Mismatch(rule);
    }
    if matches!(
        rule.action_class,
        ActionClass::Pay | ActionClass::Sign | ActionClass::Delete
    ) {
        return RuleAssessment::Mismatch(rule);
    }
    if rule.action_class == ActionClass::Send {
        let Some(thread) = &input.request.context.thread else {
            return RuleAssessment::Mismatch(rule);
        };
        if !rule.send_exception_matches(thread) || !scope_matches(rule, input) {
            return RuleAssessment::Mismatch(rule);
        }
    } else if !scope_matches(rule, input) {
        return RuleAssessment::Mismatch(rule);
    }
    RuleAssessment::Allows(rule)
}

fn scope_matches(rule: &StandingRule, input: &CheckInput<'_>) -> bool {
    let action = &input.request.action;
    let scope = &rule.scope;
    match scope.kind {
        ScopeKind::App => {
            action.target.kind == crate::model::TargetKind::App
                && action.target.value == scope.value
        }
        ScopeKind::Path => {
            action.target.kind == crate::model::TargetKind::Path
                && path_within(
                    &action.target.value,
                    &scope.value,
                    &input.request.context.workspace,
                )
        }
        ScopeKind::Domain => target_host(action).is_some_and(|url| {
            url.host == scope.value.to_ascii_lowercase()
                || url
                    .host
                    .ends_with(&format!(".{}", scope.value.to_ascii_lowercase()))
        }),
        ScopeKind::Sender => {
            action.recipients.iter().any(|value| value == &scope.value)
                || (action.target.kind == crate::model::TargetKind::Recipient
                    && action.target.value == scope.value)
        }
        ScopeKind::ActionClass => action.class.as_str() == scope.value,
        ScopeKind::Bot => input.request.actor.bot_id.as_deref() == Some(scope.value.as_str()),
        ScopeKind::Run => input.request.context.run_id == scope.value,
    }
}

fn hard_denial(input: &CheckInput<'_>) -> Option<Outcome> {
    let action = &input.request.action;
    if input.config.barred_classes.contains(&action.class) {
        return Some(deny(
            ReasonCode::DeniedBarredClass,
            MatchedRule::new(MatchedRuleKind::BarredClass).with_id(action.class.as_str()),
            format!(
                "{} is a barred action class; no approval can authorise it",
                action.class
            ),
        ));
    }
    if action.class == ActionClass::Send
        && let Some((reason, text)) = send_denial(input)
    {
        return Some(deny(
            reason,
            MatchedRule::new(MatchedRuleKind::FailClosed),
            text,
        ));
    }
    None
}

pub(crate) fn base_outcome(input: &CheckInput<'_>, assessment: &RuleAssessment<'_>) -> Outcome {
    let action = &input.request.action;
    if let Some(outcome) = hard_denial(input) {
        return outcome;
    }
    match assessment {
        RuleAssessment::Deny(reason, text) => {
            return deny(
                *reason,
                MatchedRule::new(MatchedRuleKind::StandingRule),
                text.clone(),
            );
        }
        RuleAssessment::Allows(rule) => {
            return allow(
                ReasonCode::AllowedByStandingRule,
                MatchedRule::new(MatchedRuleKind::StandingRule).with_id(&rule.id),
                format!("standing rule {} covers this action", rule.id),
            );
        }
        RuleAssessment::NotRequested | RuleAssessment::Mismatch(_) => {}
    }
    let outcome = match action.class {
        ActionClass::Read => read_outcome(input),
        ActionClass::Send => send_outcome(input),
        ActionClass::Network => domain_outcome(input),
        ActionClass::Write => path_outcome(input),
        ActionClass::Delete if action.target.kind == crate::model::TargetKind::Command => {
            command_outcome(input)
        }
        ActionClass::Delete => path_outcome(input),
        ActionClass::Execute => command_outcome(input),
        ActionClass::Pay => pay_outcome(input),
        ActionClass::Install | ActionClass::Configure => scoped_outcome(input),
        ActionClass::Sign | ActionClass::Other => park(
            ReasonCode::ParkNewConsequentialAction,
            MatchedRule::new(MatchedRuleKind::FailClosed),
            format!("{} needs a person", action.class),
        ),
    };
    match assessment {
        RuleAssessment::Mismatch(rule) if outcome.decision != Decision::Deny => park(
            ReasonCode::ParkScopeMismatch,
            MatchedRule::new(MatchedRuleKind::StandingRule).with_id(&rule.id),
            format!("standing rule {} does not cover this action", rule.id),
        ),
        _ => outcome,
    }
}

pub(crate) fn send_denial(input: &CheckInput<'_>) -> Option<(ReasonCode, String)> {
    let action = &input.request.action;
    let thread = input.request.context.thread.as_ref()?;
    if !thread.user_participated {
        return Some((
            ReasonCode::DeniedSendNotReply,
            "a send is only allowed as a reply in a thread the user participated in".to_string(),
        ));
    }
    if !thread.same_recipients {
        return Some((
            ReasonCode::DeniedSendNotReply,
            "a send is only allowed to the same recipients as the thread".to_string(),
        ));
    }
    if thread.attachment_count > 0 || !action.attachments.is_empty() {
        return Some((
            ReasonCode::DeniedAttachmentInReply,
            "a reply with an attachment needs a fresh approval".to_string(),
        ));
    }
    None
}
