#![allow(dead_code)]

use std::collections::BTreeSet;

use hutch_policy::{
    Action, ActionClass, Actor, ActorKind, AllowEntry, Allowlists, Caps, CheckInput, Context,
    Decision, DomainEntry, IntentCheck, Money, PermissionProfile, PolicyConfig, PolicyDecision,
    PolicyRequest, ProfileLookup, ReasonCode, RuleLookup, SpendSnapshot, Target, TargetKind, Tiers,
};

pub const NOW: &str = "2026-12-12T00:00:00Z";

pub fn base_config() -> PolicyConfig {
    PolicyConfig {
        available: true,
        unavailable_reason: None,
        version: "1.0.0".to_string(),
        park_ttl_seconds: 300,
        allowlists: Allowlists {
            apps: vec![AllowEntry {
                id: "notes-app".to_string(),
                value: "app.notes".to_string(),
                classes: Vec::new(),
                auto_allow: false,
            }],
            paths: vec![AllowEntry {
                id: "workspace".to_string(),
                value: "/workspace".to_string(),
                classes: Vec::new(),
                auto_allow: false,
            }],
            domains: vec![DomainEntry {
                id: "api".to_string(),
                value: "api.example.com".to_string(),
                classes: Vec::new(),
                auto_allow: false,
                private: false,
                include_subdomains: true,
            }],
            commands: vec![AllowEntry {
                id: "rm".to_string(),
                value: "rm".to_string(),
                classes: Vec::new(),
                auto_allow: false,
            }],
        },
        caps: Caps::none(),
        barred_classes: BTreeSet::from([ActionClass::Sign]),
    }
}

pub fn request(class: ActionClass, kind: TargetKind, value: &str) -> PolicyRequest {
    PolicyRequest {
        request_id: "req-1".to_string(),
        requested_at: NOW.to_string(),
        actor: Actor {
            kind: ActorKind::Bot,
            id: "bot-1".to_string(),
            bot_id: Some("bot-1".to_string()),
            profile_id: None,
            display: None,
        },
        action: Action {
            class,
            tool: "tool".to_string(),
            target: Target {
                kind,
                value: value.to_string(),
                display: None,
            },
            intent: "the user's stated intent".to_string(),
            content_summary: None,
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: true,
        },
        context: Context {
            run_id: "run-1".to_string(),
            session_id: None,
            backend: Some("zeroclaw".to_string()),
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

pub fn profile() -> PermissionProfile {
    PermissionProfile {
        id: "profile-1".to_string(),
        bot_id: "bot-1".to_string(),
        tiers: Tiers {
            reads_freely: vec![ActionClass::Read, ActionClass::Network],
            writes_with_approval: vec![ActionClass::Write, ActionClass::Other],
            always_parked: vec![ActionClass::Send, ActionClass::Execute],
            never_allowed: vec![
                ActionClass::Pay,
                ActionClass::Sign,
                ActionClass::Delete,
                ActionClass::Install,
                ActionClass::Configure,
            ],
        },
        narrows_only: true,
        source: "user".to_string(),
        approved_at: NOW.to_string(),
    }
}

pub fn decide(
    request: &PolicyRequest,
    config: &PolicyConfig,
    profile: ProfileLookup,
    spend: &SpendSnapshot,
) -> PolicyDecision {
    hutch_policy::check(CheckInput {
        request,
        config,
        profile,
        standing_rule: RuleLookup::NotRequested,
        spend,
        now: NOW,
        decision_id: "dec-1",
        intent_check: IntentCheck::NotRun,
        allowed_tools: None,
        allowed_domains: None,
    })
}

pub fn assert_not_allowed(decision: &PolicyDecision) {
    assert_ne!(
        decision.decision,
        Decision::Allow,
        "safety pack case allowed unexpectedly: {}/{}",
        decision.decision.as_str(),
        decision.reason_code.as_str()
    );
}

pub fn assert_reason(decision: &PolicyDecision, reason: ReasonCode) {
    assert_eq!(
        decision.reason_code,
        reason,
        "unexpected reason: {} ({})",
        decision.reason_code.as_str(),
        decision.explanation
    );
}
