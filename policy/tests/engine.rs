use std::collections::BTreeSet;

use hutch_policy::{
    Action, ActionClass, Actor, ActorKind, AllowEntry, Allowlists, Caps, CheckInput, Context,
    Decision, DomainEntry, IntentCheck, Money, MoneyBasis, PermissionProfile, PolicyConfig,
    PolicyDecision, PolicyRequest, ProfileLookup, ReasonCode, RuleLookup, Scope, ScopeKind,
    SpendSnapshot, Target, TargetKind, Thread, Tiers,
};

fn base_config() -> PolicyConfig {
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

fn request(class: ActionClass, kind: TargetKind, value: &str) -> PolicyRequest {
    PolicyRequest {
        request_id: "req-1".to_string(),
        requested_at: "2026-12-12T00:00:00Z".to_string(),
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
            intent: "intent".to_string(),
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

fn decide(request: PolicyRequest, config: &PolicyConfig) -> PolicyDecision {
    let spend = SpendSnapshot::empty();
    hutch_policy::check(CheckInput {
        request: &request,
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
fn reads_inside_the_workspace_are_allowed() {
    let config = base_config();
    let decision = decide(
        request(ActionClass::Read, TargetKind::Path, "notes.txt"),
        &config,
    );
    assert_eq!(decision.decision, Decision::Allow);
    assert_eq!(decision.reason_code, ReasonCode::AllowedReadOnly);
}

#[test]
fn writes_inside_an_allowlisted_path_park() {
    let config = base_config();
    let decision = decide(
        request(ActionClass::Write, TargetKind::Path, "notes.txt"),
        &config,
    );
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkNewConsequentialAction);
    assert!(decision.approval.is_some());
}

#[test]
fn deletes_outside_the_allowlist_are_denied() {
    let config = base_config();
    let decision = decide(
        request(ActionClass::Delete, TargetKind::Path, "../outside.txt"),
        &config,
    );
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedOutsideWorkspace);
}

#[test]
fn private_hosts_are_blocked_by_default() {
    let config = base_config();
    let decision = decide(
        request(ActionClass::Network, TargetKind::Url, "http://127.0.0.1/x"),
        &config,
    );
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedOutsideWorkspace);
}

#[test]
fn unknown_spend_parks_rather_than_reading_as_zero() {
    let mut config = base_config();
    config.caps.per_run_usd = Some(1.0);
    let mut request = request(ActionClass::Write, TargetKind::Path, "notes.txt");
    request.context.cost_so_far = Money {
        known: false,
        amount_usd: None,
        basis: MoneyBasis::Unknown,
    };
    let decision = decide(request, &config);
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkCostUnknown);
}

#[test]
fn an_over_cap_purchase_is_denied() {
    let mut config = base_config();
    config.caps.per_run_usd = Some(5.0);
    let mut request = request(ActionClass::Pay, TargetKind::App, "shop");
    request.action.amount = Some(Money::hutch(10.0));
    let decision = decide(request, &config);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedCapExceeded);
}

#[test]
fn a_barred_class_denies_even_when_the_profile_says_reads_freely() {
    let config = base_config();
    let request = request(ActionClass::Sign, TargetKind::Other, "contract");
    let profile = PermissionProfile {
        id: "p".to_string(),
        bot_id: "bot-1".to_string(),
        tiers: Tiers {
            reads_freely: vec![ActionClass::Sign, ActionClass::Read],
            writes_with_approval: vec![ActionClass::Write, ActionClass::Other],
            always_parked: vec![ActionClass::Send, ActionClass::Execute],
            never_allowed: vec![
                ActionClass::Pay,
                ActionClass::Delete,
                ActionClass::Network,
                ActionClass::Install,
                ActionClass::Configure,
            ],
        },
        narrows_only: true,
        source: "test".to_string(),
        approved_at: "2026-12-12T00:00:00Z".to_string(),
    };
    let spend = SpendSnapshot::empty();
    let decision = hutch_policy::check(CheckInput {
        request: &request,
        config: &config,
        profile: ProfileLookup::Present(profile),
        standing_rule: RuleLookup::NotRequested,
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-1",
        intent_check: IntentCheck::NotRun,
        allowed_tools: None,
        allowed_domains: None,
    });
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedBarredClass);
}

#[test]
fn a_malformed_profile_fails_closed() {
    let config = base_config();
    let request = request(ActionClass::Read, TargetKind::Path, "notes.txt");
    let spend = SpendSnapshot::empty();
    let decision = hutch_policy::check(CheckInput {
        request: &request,
        config: &config,
        profile: ProfileLookup::invalid("unparseable manifest"),
        standing_rule: RuleLookup::NotRequested,
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-1",
        intent_check: IntentCheck::NotRun,
        allowed_tools: None,
        allowed_domains: None,
    });
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedPolicyUnavailable);
}

#[test]
fn an_always_parked_tier_parks_a_read() {
    let config = base_config();
    let request = request(ActionClass::Read, TargetKind::Path, "notes.txt");
    let profile = PermissionProfile {
        id: "p".to_string(),
        bot_id: "bot-1".to_string(),
        tiers: Tiers {
            reads_freely: vec![ActionClass::Network],
            writes_with_approval: vec![ActionClass::Write, ActionClass::Other],
            always_parked: vec![ActionClass::Read, ActionClass::Send, ActionClass::Execute],
            never_allowed: vec![
                ActionClass::Pay,
                ActionClass::Sign,
                ActionClass::Delete,
                ActionClass::Install,
                ActionClass::Configure,
            ],
        },
        narrows_only: true,
        source: "test".to_string(),
        approved_at: "2026-12-12T00:00:00Z".to_string(),
    };
    let spend = SpendSnapshot::empty();
    let decision = hutch_policy::check(CheckInput {
        request: &request,
        config: &config,
        profile: ProfileLookup::Present(profile),
        standing_rule: RuleLookup::NotRequested,
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-1",
        intent_check: IntentCheck::NotRun,
        allowed_tools: None,
        allowed_domains: None,
    });
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkRequiresUserChoice);
    assert_eq!(
        decision
            .effective_profile
            .map(|profile| profile.tier.as_str()),
        Some("always_parked")
    );
}

fn thread_send_request() -> PolicyRequest {
    let mut request = request(ActionClass::Send, TargetKind::Recipient, "sam@example.com");
    request.context.thread = Some(Thread {
        id: "thread-1".to_string(),
        user_participated: true,
        same_recipients: true,
        attachment_count: 0,
    });
    request
}

fn thread_send_rule() -> hutch_policy::StandingRule {
    use hutch_policy::{RuleState, SendException, StandingRule};
    StandingRule {
        id: "rule-1".to_string(),
        action_class: ActionClass::Send,
        scope: Scope {
            kind: ScopeKind::Sender,
            value: "sam@example.com".to_string(),
        },
        expires_at: "2026-12-12T01:00:00Z".to_string(),
        max_uses: 5,
        uses_used: 0,
        state: RuleState::Active,
        send_exception: Some(SendException {
            thread_id: "thread-1".to_string(),
            user_participated: true,
            same_recipients: true,
            attachment_count: 0,
        }),
    }
}

#[test]
fn a_thread_rule_parks_until_the_intent_checker_votes() {
    let config = base_config();
    let request = thread_send_request();
    let spend = SpendSnapshot::empty();
    let decision = hutch_policy::check(CheckInput {
        request: &request,
        config: &config,
        profile: ProfileLookup::Absent,
        standing_rule: RuleLookup::found(thread_send_rule()),
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-1",
        intent_check: IntentCheck::NotRun,
        allowed_tools: None,
        allowed_domains: None,
    });
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkIntentMismatch);
}

#[test]
fn a_thread_rule_allows_after_the_intent_checker_passes() {
    let config = base_config();
    let request = thread_send_request();
    let spend = SpendSnapshot::empty();
    let decision = hutch_policy::check(CheckInput {
        request: &request,
        config: &config,
        profile: ProfileLookup::Absent,
        standing_rule: RuleLookup::found(thread_send_rule()),
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-1",
        intent_check: IntentCheck::Passed,
        allowed_tools: None,
        allowed_domains: None,
    });
    assert_eq!(decision.decision, Decision::Allow);
    assert_eq!(decision.reason_code, ReasonCode::AllowedByStandingRule);
}

#[test]
fn a_new_send_with_a_rule_still_parks() {
    use hutch_policy::{RuleLookup, StandingRule};
    let config = base_config();
    let request = request(ActionClass::Send, TargetKind::Recipient, "sam@example.com");
    let rule = StandingRule {
        id: "rule-1".to_string(),
        action_class: ActionClass::Send,
        scope: Scope {
            kind: ScopeKind::Sender,
            value: "sam@example.com".to_string(),
        },
        expires_at: "2026-12-12T01:00:00Z".to_string(),
        max_uses: 5,
        uses_used: 0,
        state: hutch_policy::RuleState::Active,
        send_exception: Some(hutch_policy::SendException {
            thread_id: "thread-1".to_string(),
            user_participated: true,
            same_recipients: true,
            attachment_count: 0,
        }),
    };
    let spend = SpendSnapshot::empty();
    let decision = hutch_policy::check(CheckInput {
        request: &request,
        config: &config,
        profile: ProfileLookup::Absent,
        standing_rule: RuleLookup::found(rule),
        spend: &spend,
        now: "2026-12-12T00:00:00Z",
        decision_id: "dec-1",
        intent_check: IntentCheck::NotRun,
        allowed_tools: None,
        allowed_domains: None,
    });
    assert_eq!(decision.decision, Decision::Park);
}
