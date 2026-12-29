//! PolicyGate wiring for per-assistant allowed sites: the gate reads the
//! assistant's capability grant fresh for every browser action and refuses a
//! host that is on only one of the two lists.

#[path = "support/mod.rs"]
mod support;

use std::sync::Arc;

use hutch_daemon::bots::config::{AllowedDomain, BotConfig, MemoryConfig, Schedule, save};
use hutch_daemon::policy::{ActionProposal, GateOutcome, PolicyGate};
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::supervisor::paths;
use hutch_policy::{Action, ActionClass, Decision, Target, TargetKind};

use support::TestDir;

fn setup(name: &str) -> (TestDir, Arc<Store>, PolicyGate) {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let policy = format!(
        r#"{{"policy_version":"1.1.0","workspace":"{}","park_ttl_seconds":60,"barred_classes":["sign"],
            "allowlists":{{"paths":[],"commands":[],"domains":[
              {{"id":"shop","value":"shop.example.com","auto_allow":true}},
              {{"id":"docs","value":"docs.python.org","auto_allow":true}}
            ]}},"caps":{{}},"profile_by_bot":{{}}}}"#,
        workspace.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
    let store = Arc::new(Store::open(paths::transcript_path(&app_data)).expect("store"));
    store
        .start_run(RunStart {
            run_id: "run-sites".to_string(),
            session_id: Some("sess-sites".to_string()),
            prompt: "open the shop and docs".to_string(),
            bot_id: "research".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-29T00:00:00Z".to_string(),
        })
        .expect("run");
    let gate = PolicyGate::open(&app_data, Arc::clone(&store)).expect("gate");
    (dir, store, gate)
}

fn write_agent(app_data: &std::path::Path, sites: &[&str]) {
    save(
        app_data,
        &BotConfig {
            id: "research".to_string(),
            name: "Research".to_string(),
            face: "robot".to_string(),
            job_description: "browses".to_string(),
            persona: String::new(),
            tools: vec![
                "hutch.computer_open".to_string(),
                "hutch.computer_snapshot".to_string(),
                "web_fetch".to_string(),
            ],
            workspace: app_data.join("workspace").to_string_lossy().to_string(),
            schedule: Schedule::Manual,
            triggers: Vec::new(),
            memory: MemoryConfig::default(),
            origin: Default::default(),
            delegates: Vec::new(),
            allowed_domains: sites
                .iter()
                .map(|site| AllowedDomain {
                    value: site.to_string(),
                    include_subdomains: false,
                    added_at: "2026-12-29T00:00:00Z".to_string(),
                })
                .collect(),
        },
    )
    .expect("agent");
}

fn proposal(tool: &str, class: ActionClass, url: &str) -> ActionProposal {
    ActionProposal {
        action: Action {
            class,
            tool: tool.to_string(),
            target: Target {
                kind: TargetKind::Url,
                value: url.to_string(),
                display: None,
            },
            intent: "open the shop and docs".to_string(),
            content_summary: Some(format!("open {url}")),
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: class == ActionClass::Read,
        },
        summary: format!("open {url}"),
        summary_truncated: false,
        source_approval_id: "tool-call-1".to_string(),
        correlated_tool_call_id: Some("call-1".to_string()),
    }
}

fn decide(gate: &PolicyGate, call: &ActionProposal) -> Decision {
    match gate
        .evaluate_action("run-sites", call, "2026-12-29T00:00:01Z")
        .expect("evaluate")
    {
        GateOutcome::Immediate(decision) => decision.decision,
        GateOutcome::Parked { decision, .. } => decision.decision,
    }
}

#[test]
fn the_gate_reads_the_agents_sites_and_requires_both_lists() {
    let (dir, _store, gate) = setup("sites-gate");
    let shop = proposal(
        "hutch.computer_open",
        ActionClass::Network,
        "https://shop.example.com/",
    );
    let docs = proposal(
        "hutch.computer_open",
        ActionClass::Network,
        "https://docs.python.org/",
    );
    write_agent(&dir.app_data(), &["shop.example.com"]);
    assert_eq!(decide(&gate, &shop), Decision::Allow);
    assert_eq!(
        decide(&gate, &docs),
        Decision::Deny,
        "a policy-only host is refused"
    );
    write_agent(&dir.app_data(), &[]);
    assert_eq!(
        decide(&gate, &shop),
        Decision::Deny,
        "an empty grant refuses every site"
    );
    write_agent(&dir.app_data(), &["docs.python.org"]);
    assert_eq!(decide(&gate, &shop), Decision::Deny);
    assert_eq!(decide(&gate, &docs), Decision::Allow);
    let read = proposal(
        "hutch.computer_snapshot",
        ActionClass::Read,
        "https://docs.python.org/3/",
    );
    assert_eq!(decide(&gate, &read), Decision::Allow);
    write_agent(&dir.app_data(), &["shop.example.com"]);
    assert_eq!(decide(&gate, &read), Decision::Deny);
}

#[test]
fn a_non_browser_tool_keeps_the_global_policy_and_its_own_grant() {
    let (dir, _store, gate) = setup("sites-gate-web");
    write_agent(&dir.app_data(), &[]);
    let fetch = proposal(
        "web_fetch",
        ActionClass::Network,
        "https://docs.python.org/",
    );
    // The policy entry allows docs.python.org; the per-agent browser list does
    // not apply to the non-browser tool.
    let outcome = gate
        .evaluate_action("run-sites", &fetch, "2026-12-29T00:00:01Z")
        .expect("evaluate");
    let decision = match outcome {
        GateOutcome::Immediate(decision) => decision.decision,
        GateOutcome::Parked { decision, .. } => decision.decision,
    };
    assert_ne!(decision, Decision::Deny, "global policy still applies");
}
