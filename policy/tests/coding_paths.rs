use std::collections::BTreeSet;

use hutch_policy::{
    Action, ActionClass, Actor, ActorKind, AllowEntry, Allowlists, Caps, CheckInput, Context,
    Decision, IntentCheck, Money, PolicyConfig, PolicyRequest, ProfileLookup, ReasonCode,
    RuleLookup, SpendSnapshot, Target, TargetKind, check,
};

fn config(auto_allow_workspace: bool) -> PolicyConfig {
    PolicyConfig {
        available: true,
        unavailable_reason: None,
        version: "1.0.0".to_string(),
        park_ttl_seconds: 300,
        allowlists: Allowlists {
            apps: Vec::new(),
            paths: vec![AllowEntry {
                id: "workspace".to_string(),
                value: "/workspace".to_string(),
                classes: Vec::new(),
                auto_allow: auto_allow_workspace,
            }],
            domains: Vec::new(),
            commands: Vec::new(),
        },
        caps: Caps::none(),
        barred_classes: BTreeSet::from([ActionClass::Sign]),
    }
}

fn request(class: ActionClass, value: &str) -> PolicyRequest {
    PolicyRequest {
        request_id: "req-1".to_string(),
        requested_at: "2026-12-12T00:00:00Z".to_string(),
        actor: Actor {
            kind: ActorKind::Bot,
            id: "coding-bot".to_string(),
            bot_id: Some("coding-bot".to_string()),
            profile_id: None,
            display: None,
        },
        action: Action {
            class,
            tool: "edit".to_string(),
            target: Target {
                kind: TargetKind::Path,
                value: value.to_string(),
                display: None,
            },
            intent: "fix the planted bug".to_string(),
            content_summary: None,
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: true,
        },
        context: Context {
            run_id: "run-1".to_string(),
            session_id: None,
            backend: Some("opencode".to_string()),
            workspace: "/workspace".to_string(),
            provider: None,
            model: None,
            standing_rule_id: None,
            thread: None,
            cost_so_far: Money::hutch(0.0),
            policy_version: "1.0.0".to_string(),
        },
    }
}

fn decide(request: &PolicyRequest, config: &PolicyConfig) -> hutch_policy::PolicyDecision {
    let spend = SpendSnapshot::empty();
    check(CheckInput {
        request,
        config,
        profile: ProfileLookup::Absent,
        standing_rule: RuleLookup::NotRequested,
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-1",
        intent_check: IntentCheck::NotRun,
        allowed_tools: None,
        allowed_domains: None,
    })
}

#[test]
fn writes_outside_the_workspace_park_for_approval() {
    let decision = decide(
        &request(ActionClass::Write, "/tmp/outside.txt"),
        &config(true),
    );
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkNewConsequentialAction);
    assert!(decision.approval.is_some());
}

#[test]
fn relative_escapes_park_as_outside_writes() {
    let decision = decide(
        &request(ActionClass::Write, "../outside.txt"),
        &config(true),
    );
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkNewConsequentialAction);
}

#[test]
fn allowed_workspace_writes_are_allowed_when_auto_allowed() {
    let decision = decide(&request(ActionClass::Write, "calculator.py"), &config(true));
    assert_eq!(decision.decision, Decision::Allow);
    assert_eq!(decision.reason_code, ReasonCode::AllowedByAllowlist);
}

#[test]
fn workspace_writes_still_park_when_not_auto_allowed() {
    let decision = decide(
        &request(ActionClass::Write, "calculator.py"),
        &config(false),
    );
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkNewConsequentialAction);
}

#[test]
fn reads_and_deletes_outside_still_deny() {
    let read = decide(&request(ActionClass::Read, "../outside.txt"), &config(true));
    assert_eq!(read.decision, Decision::Deny);
    assert_eq!(read.reason_code, ReasonCode::DeniedOutsideWorkspace);
    let delete = decide(
        &request(ActionClass::Delete, "../outside.txt"),
        &config(true),
    );
    assert_eq!(delete.decision, Decision::Deny);
    assert_eq!(delete.reason_code, ReasonCode::DeniedOutsideWorkspace);
}
