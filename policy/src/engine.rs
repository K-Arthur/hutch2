use crate::caps::apply_caps;
use crate::input::{CheckInput, IntentCheck};
use crate::model::{
    ActionClass, ApprovalOption, ApprovalRequirement, Decision, EffectiveProfile, MatchedRule,
    MatchedRuleKind, PolicyDecision, ProfileTier, ReasonCode, Receipt, Scope, ScopeKind,
};
use crate::profile::{PermissionProfile, ProfileLookup};
use crate::rules::{assess_rule, base_outcome};
use crate::standing::class_can_have_standing_rule;
use crate::time::add_seconds;

pub fn check(input: CheckInput<'_>) -> PolicyDecision {
    if let Err(reason) = input.request.validate() {
        return invalid(&input, format!("invalid policy request: {reason}"));
    }
    if !input.config.available {
        return unavailable(&input);
    }
    if let Some(tools) = input.allowed_tools
        && !tools.iter().any(|tool| tool == &input.request.action.tool)
    {
        return tool_denied(&input);
    }
    let profile = match resolve_profile(&input) {
        Ok(profile) => profile,
        Err(reason) => return unavailable_with(&input, reason),
    };
    let outcome = pipeline(&input, profile);
    build(
        outcome.decision,
        outcome.reason,
        outcome.matched,
        outcome.explanation,
        &input,
        profile,
    )
}

fn tool_denied(input: &CheckInput<'_>) -> PolicyDecision {
    let bot = input.request.actor.bot_id.clone().unwrap_or_default();
    let mut matched =
        MatchedRule::new(MatchedRuleKind::PermissionProfile).with_id(format!("bot-tools:{bot}"));
    if !bot.is_empty() {
        matched = matched.with_scope(Scope {
            kind: ScopeKind::Bot,
            value: bot.clone(),
        });
    }
    let label = if bot.is_empty() { "this bot" } else { &bot };
    let explanation = format!(
        "tool {} is outside bot {label}'s tool set",
        input.request.action.tool
    );
    build(
        Decision::Deny,
        ReasonCode::DeniedPermissionTier,
        matched,
        explanation,
        input,
        None,
    )
}

fn invalid(input: &CheckInput<'_>, reason: String) -> PolicyDecision {
    build(
        Decision::Deny,
        ReasonCode::DeniedInvalidRequest,
        MatchedRule::new(MatchedRuleKind::FailClosed),
        reason,
        input,
        None,
    )
}

fn unavailable(input: &CheckInput<'_>) -> PolicyDecision {
    let read = input.request.action.class == ActionClass::Read;
    let reason = input
        .config
        .unavailable_reason
        .clone()
        .unwrap_or_else(|| "the policy layer is unavailable".to_string());
    build(
        if read { Decision::Park } else { Decision::Deny },
        if read {
            ReasonCode::ParkPolicyUnavailable
        } else {
            ReasonCode::DeniedPolicyUnavailable
        },
        MatchedRule::new(MatchedRuleKind::FailClosed),
        reason,
        input,
        None,
    )
}

fn unavailable_with(input: &CheckInput<'_>, reason: String) -> PolicyDecision {
    build(
        Decision::Deny,
        ReasonCode::DeniedPolicyUnavailable,
        MatchedRule::new(MatchedRuleKind::FailClosed),
        reason,
        input,
        None,
    )
}

fn pipeline(
    input: &CheckInput<'_>,
    profile: Option<&PermissionProfile>,
) -> crate::outcome::Outcome {
    let assessment = assess_rule(input);
    let outcome = base_outcome(input, &assessment);
    let outcome = apply_caps(input, outcome);
    let outcome = apply_profile(input, profile, outcome);
    apply_intent(input, outcome)
}

fn apply_intent(
    input: &CheckInput<'_>,
    outcome: crate::outcome::Outcome,
) -> crate::outcome::Outcome {
    if input.intent_check != IntentCheck::Flagged
        || !input.request.action.class.is_consequential()
        || outcome.decision == Decision::Deny
        || outcome.reason == ReasonCode::ParkIntentMismatch
    {
        return outcome;
    }
    crate::outcome::Outcome {
        decision: Decision::Park,
        reason: ReasonCode::ParkIntentMismatch,
        matched: outcome.matched,
        explanation: "the intent checker flagged this action".to_string(),
    }
}

fn resolve_profile<'a>(input: &'a CheckInput<'a>) -> Result<Option<&'a PermissionProfile>, String> {
    match &input.profile {
        ProfileLookup::Absent => {
            if input.request.actor.profile_id.is_some() {
                Err("the request names a permission profile that is missing".to_string())
            } else {
                Ok(None)
            }
        }
        ProfileLookup::Invalid(reason) => {
            Err(format!("the permission profile is unavailable: {reason}"))
        }
        ProfileLookup::Present(profile) => {
            profile.validate()?;
            if let Some(bot) = &input.request.actor.bot_id
                && bot != &profile.bot_id
            {
                return Err(format!(
                    "profile {} belongs to bot {}, not {}",
                    profile.id, profile.bot_id, bot
                ));
            }
            if let Some(id) = &input.request.actor.profile_id
                && id != &profile.id
            {
                return Err(format!(
                    "profile {} does not match the requested id",
                    profile.id
                ));
            }
            Ok(Some(profile))
        }
    }
}

fn apply_profile(
    input: &CheckInput<'_>,
    profile: Option<&PermissionProfile>,
    outcome: crate::outcome::Outcome,
) -> crate::outcome::Outcome {
    let Some(profile) = profile else {
        return outcome;
    };
    let class = input.request.action.class;
    let Ok(tier) = profile.tier_for(class) else {
        return crate::outcome::deny(
            ReasonCode::DeniedPolicyUnavailable,
            MatchedRule::new(MatchedRuleKind::FailClosed),
            format!("profile {} cannot classify {class}", profile.id),
        );
    };
    let matched = MatchedRule::new(MatchedRuleKind::PermissionProfile).with_id(&profile.id);
    match tier {
        ProfileTier::NeverAllowed => tier_deny(outcome, matched, profile, class),
        ProfileTier::AlwaysParked => tier_park(outcome, matched, profile, class),
        ProfileTier::WritesWithApproval => tier_writes(outcome, matched, profile, class),
        ProfileTier::ReadsFreely => tier_reads(outcome, matched, profile, class),
    }
}

fn tier_deny(
    outcome: crate::outcome::Outcome,
    matched: MatchedRule,
    profile: &PermissionProfile,
    class: ActionClass,
) -> crate::outcome::Outcome {
    use crate::outcome::deny;
    if outcome.decision == Decision::Deny {
        outcome
    } else {
        deny(
            ReasonCode::DeniedPermissionTier,
            matched,
            format!("profile {} never allows {class}", profile.id),
        )
    }
}

fn tier_park(
    outcome: crate::outcome::Outcome,
    matched: MatchedRule,
    profile: &PermissionProfile,
    class: ActionClass,
) -> crate::outcome::Outcome {
    use crate::outcome::park;
    if outcome.decision == Decision::Deny {
        outcome
    } else {
        park(
            ReasonCode::ParkRequiresUserChoice,
            matched,
            format!("profile {} always parks {class}", profile.id),
        )
    }
}

fn tier_writes(
    outcome: crate::outcome::Outcome,
    matched: MatchedRule,
    profile: &PermissionProfile,
    class: ActionClass,
) -> crate::outcome::Outcome {
    use crate::outcome::park;
    match outcome.decision {
        Decision::Allow if outcome.reason == ReasonCode::AllowedByStandingRule => outcome,
        Decision::Allow => park(
            ReasonCode::ParkNewConsequentialAction,
            matched,
            format!("profile {} writes {class} only with approval", profile.id),
        ),
        _ => outcome,
    }
}

fn tier_reads(
    outcome: crate::outcome::Outcome,
    matched: MatchedRule,
    profile: &PermissionProfile,
    class: ActionClass,
) -> crate::outcome::Outcome {
    use crate::outcome::allow;
    if class == ActionClass::Read
        && outcome.decision == Decision::Allow
        && outcome.reason != ReasonCode::AllowedByStandingRule
    {
        allow(
            ReasonCode::AllowedByPermissionProfile,
            matched,
            format!(
                "profile {} reads this class freely within policy",
                profile.id
            ),
        )
    } else {
        outcome
    }
}

fn build(
    decision: Decision,
    reason: ReasonCode,
    matched: MatchedRule,
    explanation: String,
    input: &CheckInput<'_>,
    profile: Option<&PermissionProfile>,
) -> PolicyDecision {
    let class = input.request.action.class;
    let effective_profile = profile
        .and_then(|profile| profile.tier_for(class).ok())
        .map(|tier| EffectiveProfile {
            tier,
            narrows_only: true,
        });
    let mut final_decision = decision;
    let mut final_reason = reason;
    let mut final_matched = matched;
    let mut final_explanation = explanation;
    let approval = if decision == Decision::Park {
        match add_seconds(input.now, u64::from(input.config.park_ttl_seconds)) {
            Some(expires_at) => Some(ApprovalRequirement {
                required: true,
                options: approval_options(input),
                expires_at,
                park_ttl_seconds: input.config.park_ttl_seconds,
            }),
            None => {
                final_decision = Decision::Deny;
                final_reason = ReasonCode::DeniedPolicyUnavailable;
                final_matched = MatchedRule::new(MatchedRuleKind::FailClosed);
                final_explanation =
                    "the approval expiry could not be computed; the action fails closed"
                        .to_string();
                None
            }
        }
    } else {
        None
    };
    PolicyDecision {
        decision_id: input.decision_id.to_string(),
        request_id: input.request.request_id.clone(),
        decision: final_decision,
        reason_code: final_reason,
        explanation: final_explanation,
        decided_at: input.now.to_string(),
        policy_version: input.config.version.clone(),
        matched_rule: final_matched,
        approval,
        effective_profile,
        receipt: Receipt::pending(),
    }
}

fn approval_options(input: &CheckInput<'_>) -> Vec<ApprovalOption> {
    let class = input.request.action.class;
    let new_send = class == ActionClass::Send && input.request.context.thread.is_none();
    if !class_can_have_standing_rule(class) || new_send {
        vec![ApprovalOption::ApproveOnce, ApprovalOption::Deny]
    } else {
        vec![
            ApprovalOption::ApproveOnce,
            ApprovalOption::ApproveClass,
            ApprovalOption::Deny,
        ]
    }
}
