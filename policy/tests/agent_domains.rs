use std::collections::BTreeSet;

use hutch_policy::{
    Action, ActionClass, Actor, ActorKind, Allowlists, Caps, CheckInput, Context, Decision,
    DomainEntry, DomainGrant, IntentCheck, Money, PolicyConfig, PolicyRequest, ProfileLookup,
    ReasonCode, RuleLookup, SpendSnapshot, Target, TargetKind,
};

fn config() -> PolicyConfig {
    PolicyConfig {
        available: true,
        unavailable_reason: None,
        version: "1.1.0".to_string(),
        park_ttl_seconds: 300,
        allowlists: Allowlists {
            apps: Vec::new(),
            paths: Vec::new(),
            commands: Vec::new(),
            domains: vec![
                DomainEntry {
                    id: "shop".to_string(),
                    value: "shop.example.com".to_string(),
                    classes: Vec::new(),
                    auto_allow: true,
                    private: false,
                    include_subdomains: true,
                },
                DomainEntry {
                    id: "docs".to_string(),
                    value: "docs.python.org".to_string(),
                    classes: Vec::new(),
                    auto_allow: false,
                    private: false,
                    include_subdomains: false,
                },
                DomainEntry {
                    id: "exact".to_string(),
                    value: "exact.example.com".to_string(),
                    classes: Vec::new(),
                    auto_allow: true,
                    private: false,
                    include_subdomains: false,
                },
            ],
        },
        caps: Caps::none(),
        barred_classes: BTreeSet::from([ActionClass::Sign]),
    }
}

fn request(class: ActionClass, tool: &str, url: &str) -> PolicyRequest {
    PolicyRequest {
        request_id: "req-1".to_string(),
        requested_at: "2026-12-20T00:00:00Z".to_string(),
        actor: Actor {
            kind: ActorKind::Bot,
            id: "research".to_string(),
            bot_id: Some("research".to_string()),
            profile_id: None,
            display: None,
        },
        action: Action {
            class,
            tool: tool.to_string(),
            target: Target {
                kind: TargetKind::Url,
                value: url.to_string(),
                display: None,
            },
            intent: "check".to_string(),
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
            policy_version: "1.1.0".to_string(),
        },
    }
}

fn decide(request: &PolicyRequest, grants: Option<&[DomainGrant]>) -> hutch_policy::PolicyDecision {
    let spend = SpendSnapshot::empty();
    hutch_policy::check(CheckInput {
        request,
        config: &config(),
        profile: ProfileLookup::Absent,
        standing_rule: RuleLookup::NotRequested,
        spend: &spend,
        now: "2026-12-20T00:00:01Z",
        decision_id: "dec-1",
        intent_check: IntentCheck::NotRun,
        allowed_tools: None,
        allowed_domains: grants,
    })
}

fn grant(value: &str, include_subdomains: bool) -> DomainGrant {
    DomainGrant {
        value: value.to_string(),
        include_subdomains,
    }
}

#[test]
fn an_agent_grant_may_only_narrow_the_global_policy() {
    let shop = request(
        ActionClass::Network,
        "hutch.computer_open",
        "https://shop.example.com/cart",
    );
    assert_eq!(decide(&shop, None).decision, Decision::Allow);
    assert_eq!(
        decide(&shop, Some(&[grant("shop.example.com", false)])).decision,
        Decision::Allow
    );
    for grants in [
        vec![],
        vec![grant("docs.python.org", false)],
        vec![grant("other.example.com", true)],
    ] {
        let decision = decide(&shop, Some(&grants));
        assert_eq!(decision.decision, Decision::Deny, "{grants:?}");
        assert_eq!(decision.reason_code, ReasonCode::DeniedOutsideWorkspace);
    }
    let pending = request(
        ActionClass::Network,
        "hutch.computer_open",
        "https://docs.python.org/3/",
    );
    assert_eq!(
        decide(&pending, Some(&[grant("docs.python.org", false)])).decision,
        Decision::Park
    );
}

#[test]
fn a_subdomain_needs_both_the_grant_and_the_policy_to_cover_it() {
    let sub = request(
        ActionClass::Network,
        "hutch.computer_open",
        "https://checkout.shop.example.com/pay",
    );
    assert_eq!(
        decide(&sub, Some(&[grant("shop.example.com", false)])).decision,
        Decision::Deny
    );
    assert_eq!(
        decide(&sub, Some(&[grant("shop.example.com", true)])).decision,
        Decision::Allow
    );
    let exact_sub = request(
        ActionClass::Network,
        "hutch.computer_open",
        "https://www.exact.example.com/",
    );
    assert_eq!(
        decide(&exact_sub, Some(&[grant("exact.example.com", true)])).decision,
        Decision::Deny,
        "the grant cannot widen an exact-host policy entry"
    );
    let lookalike = request(
        ActionClass::Network,
        "hutch.computer_open",
        "https://shop.example.com.evil.test/",
    );
    assert_eq!(
        decide(&lookalike, Some(&[grant("shop.example.com", true)])).decision,
        Decision::Deny
    );
}

#[test]
fn a_read_also_needs_the_site_in_both_lists() {
    let read = request(
        ActionClass::Read,
        "hutch.computer_snapshot",
        "https://shop.example.com/",
    );
    assert_eq!(decide(&read, Some(&[])).decision, Decision::Deny);
    assert_eq!(
        decide(&read, Some(&[grant("shop.example.com", false)])).decision,
        Decision::Allow
    );
}
