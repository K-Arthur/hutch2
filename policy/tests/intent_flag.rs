mod common;

use common::{base_config, profile, request};
use hutch_policy::{
    ActionClass, CheckInput, Decision, IntentCheck, ProfileLookup, ReasonCode, RuleLookup,
    SpendSnapshot, TargetKind,
};

fn flagged(
    input_request: &hutch_policy::PolicyRequest,
    config: &hutch_policy::PolicyConfig,
) -> hutch_policy::PolicyDecision {
    let spend = SpendSnapshot::empty();
    hutch_policy::check(CheckInput {
        request: input_request,
        config,
        profile: ProfileLookup::Absent,
        standing_rule: RuleLookup::NotRequested,
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-flag",
        intent_check: IntentCheck::Flagged,
        allowed_tools: None,
        allowed_domains: None,
    })
}

#[test]
fn a_flagged_allowed_action_parks_with_the_intent_mismatch_reason() {
    let mut config = base_config();
    config.allowlists.paths[0].auto_allow = true;
    let write = request(ActionClass::Write, TargetKind::Path, "notes.txt");
    let decision = flagged(&write, &config);
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkIntentMismatch);
    assert_eq!(decision.matched_rule.kind.as_str(), "allowlist");
    assert!(decision.approval.is_some());
    assert_eq!(
        decision
            .effective_profile
            .map(|profile| profile.tier.as_str()),
        None
    );
}

#[test]
fn a_flagged_action_that_would_deny_stays_denied() {
    let config = base_config();
    let read = request(ActionClass::Read, TargetKind::Path, "../outside.txt");
    let decision = flagged(&read, &config);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedOutsideWorkspace);

    let delete = request(ActionClass::Delete, TargetKind::Path, "../outside.txt");
    let decision = flagged(&delete, &config);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedOutsideWorkspace);
}

#[test]
fn flagging_a_read_is_not_a_consequential_gate() {
    let config = base_config();
    let read = request(ActionClass::Read, TargetKind::Path, "notes.txt");
    let decision = flagged(&read, &config);
    assert_eq!(decision.decision, Decision::Allow);
    assert_eq!(decision.reason_code, ReasonCode::AllowedReadOnly);
}

#[test]
fn a_flagged_action_with_a_profile_still_parks_for_the_human() {
    let config = base_config();
    let write = request(ActionClass::Write, TargetKind::Path, "notes.txt");
    let spend = SpendSnapshot::empty();
    let decision = hutch_policy::check(CheckInput {
        request: &write,
        config: &config,
        profile: ProfileLookup::Present(profile()),
        standing_rule: RuleLookup::NotRequested,
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-flag",
        intent_check: IntentCheck::Flagged,
        allowed_tools: None,
        allowed_domains: None,
    });
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkIntentMismatch);
    assert!(decision.approval.is_some());
}
