use crate::bots::config::Schedule;
use crate::json::Json;

use super::tests::{Keychain, agent, profile, request};
use super::{EntrySpec, Outcome, export, install, review};

#[test]
fn a_skill_tool_names_its_skill_id_and_bad_skill_ids_are_refused() {
    let keychain = Keychain::default();
    let source = profile("skill");
    agent(
        &source.dir,
        "lead",
        &["skill.demo.run"],
        Schedule::Manual,
        &[],
    );
    let mut req = request("1.0.0");
    req.agent_ids = vec!["lead".to_string()];
    req.entry = EntrySpec {
        kind: "dm".to_string(),
        title: "Demo".to_string(),
        lead: "lead".to_string(),
        members: Vec::new(),
        mention_rule: "lead".to_string(),
        opening_message: None,
    };
    req.skills = vec!["demo".to_string()];
    let same = |value: &Json| value.clone();
    let (package, _) = export(&source.dir, &keychain, &same, &req).expect("export");
    let clean = profile("skill-clean");
    let shown = review(&clean.dir, &keychain, &package).expect("review");
    assert!(shown.to_string().contains("use the demo skill"), "{shown}");
    assert!(
        shown.to_string().contains("\"missing_skills\":[\"demo\"]"),
        "{shown}"
    );
    req.skills = vec!["../escape".to_string()];
    let error = export(&source.dir, &keychain, &same, &req).expect_err("bad skill id");
    assert_eq!((error.status, error.code), (400, "invalid_export"));
}

#[test]
fn an_update_applies_the_new_entry_preset() {
    let keychain = Keychain::default();
    let source = profile("update-entry");
    agent(&source.dir, "lead", &["read_file"], Schedule::Manual, &[]);
    agent(&source.dir, "helper", &["read_file"], Schedule::Manual, &[]);
    agent(&source.dir, "third", &["read_file"], Schedule::Manual, &[]);
    let same = |value: &Json| value.clone();
    let (package, digest) = export(&source.dir, &keychain, &same, &request("1.0.0")).expect("v1");
    let clean = profile("update-entry-clean");
    let Outcome::Installed(installed) =
        install(&clean.conversations, &package, &digest).expect("install")
    else {
        panic!("expected install");
    };
    let conversation = installed.conversation_id.clone().expect("conversation");
    let mut next = request("1.1.0");
    next.agent_ids = vec!["lead".to_string(), "third".to_string()];
    next.entry = EntrySpec {
        kind: "group".to_string(),
        title: "New Desk".to_string(),
        lead: "lead".to_string(),
        members: vec!["third".to_string()],
        mention_rule: "mentions_only".to_string(),
        opening_message: None,
    };
    let (newer, newer_digest) = export(&source.dir, &keychain, &same, &next).expect("v2");
    install(&clean.conversations, &newer, &newer_digest).expect("offer");
    let (applied, gone) = super::apply_update(&clean.conversations, "desk").expect("apply");
    assert_eq!(applied.version, "1.1.0");
    assert_eq!(gone, vec!["desk-helper".to_string()]);
    let meta = clean.conversations.get(&conversation).expect("meta");
    assert_eq!(meta.title, "New Desk");
    assert_eq!(meta.mention_rule, "mentions_only");
    assert_eq!(meta.agents(), vec!["desk-lead", "desk-third"]);
}

#[test]
fn a_template_that_returns_in_a_later_version_is_restored() {
    let keychain = Keychain::default();
    let source = profile("update-return");
    agent(&source.dir, "lead", &["read_file"], Schedule::Manual, &[]);
    agent(&source.dir, "helper", &["read_file"], Schedule::Manual, &[]);
    agent(&source.dir, "third", &["read_file"], Schedule::Manual, &[]);
    let same = |value: &Json| value.clone();
    let (v1, d1) = export(&source.dir, &keychain, &same, &request("1.0.0")).expect("v1");
    let clean = profile("update-return-clean");
    install(&clean.conversations, &v1, &d1).expect("install");
    let mut v2_req = request("1.1.0");
    v2_req.agent_ids = vec!["lead".to_string(), "third".to_string()];
    v2_req.entry = EntrySpec {
        kind: "group".to_string(),
        title: "Desk".to_string(),
        lead: "lead".to_string(),
        members: vec!["third".to_string()],
        mention_rule: "lead".to_string(),
        opening_message: None,
    };
    let (v2, d2) = export(&source.dir, &keychain, &same, &v2_req).expect("v2");
    install(&clean.conversations, &v2, &d2).expect("offer v2");
    let (_, gone) = super::apply_update(&clean.conversations, "desk").expect("apply v2");
    assert_eq!(gone, vec!["desk-helper".to_string()]);
    crate::agents::set_state(
        &clean.dir,
        "desk-helper",
        crate::bots::lifecycle::AgentState::Archived,
    )
    .expect("archive gone");
    assert!(crate::bots::lifecycle::is_archived(&clean.dir, "desk-helper").expect("archived"));
    let mut v3_req = request("1.2.0");
    v3_req.agent_ids = vec![
        "lead".to_string(),
        "helper".to_string(),
        "third".to_string(),
    ];
    v3_req.entry = EntrySpec {
        kind: "group".to_string(),
        title: "Desk".to_string(),
        lead: "lead".to_string(),
        members: vec!["helper".to_string(), "third".to_string()],
        mention_rule: "lead".to_string(),
        opening_message: None,
    };
    let (v3, d3) = export(&source.dir, &keychain, &same, &v3_req).expect("v3");
    install(&clean.conversations, &v3, &d3).expect("offer v3");
    let (applied, gone) = super::apply_update(&clean.conversations, "desk").expect("apply v3");
    assert_eq!(applied.version, "1.2.0");
    assert!(gone.is_empty());
    assert!(!crate::bots::lifecycle::is_archived(&clean.dir, "desk-helper").expect("active"));
    let meta = clean
        .conversations
        .get(applied.conversation_id.as_deref().expect("conversation"))
        .expect("meta");
    let mut agents = meta.agents();
    agents.sort();
    assert_eq!(agents, vec!["desk-helper", "desk-lead", "desk-third"]);
}

#[test]
fn a_removed_package_installs_again_and_restores_its_agents_and_preset() {
    let keychain = Keychain::default();
    let source = profile("reinstall");
    agent(&source.dir, "lead", &["read_file"], Schedule::Manual, &[]);
    agent(&source.dir, "helper", &["read_file"], Schedule::Manual, &[]);
    let same = |value: &Json| value.clone();
    let (package, digest) =
        export(&source.dir, &keychain, &same, &request("1.0.0")).expect("export");
    let clean = profile("reinstall-clean");
    let Outcome::Installed(first) =
        install(&clean.conversations, &package, &digest).expect("install")
    else {
        panic!("expected install");
    };
    let conversation = first.conversation_id.clone().expect("conversation");
    super::remove(&clean.conversations, "desk").expect("remove");
    for id in ["desk-lead", "desk-helper"] {
        crate::agents::set_state(&clean.dir, id, crate::bots::lifecycle::AgentState::Archived)
            .expect("archive");
    }
    let shown = review(&clean.dir, &keychain, &package).expect("review");
    assert!(shown.to_string().contains("\"conflicts\":[]"), "{shown}");
    let Outcome::Installed(second) =
        install(&clean.conversations, &package, &digest).expect("reinstall")
    else {
        panic!("expected install");
    };
    assert_eq!(second.agent_ids, first.agent_ids);
    assert_eq!(
        second.conversation_id.as_deref(),
        Some(conversation.as_str())
    );
    for id in ["desk-lead", "desk-helper"] {
        assert!(!crate::bots::lifecycle::is_archived(&clean.dir, id).expect("state"));
    }
    let meta = clean.conversations.get(&conversation).expect("meta");
    assert!(!meta.archived);
}

#[test]
fn a_removed_package_never_takes_over_a_user_agent_with_its_id() {
    let keychain = Keychain::default();
    let source = profile("takeover");
    agent(&source.dir, "lead", &["read_file"], Schedule::Manual, &[]);
    agent(&source.dir, "helper", &["read_file"], Schedule::Manual, &[]);
    let same = |value: &Json| value.clone();
    let (package, digest) =
        export(&source.dir, &keychain, &same, &request("1.0.0")).expect("export");
    let clean = profile("takeover-clean");
    agent(&clean.dir, "desk-lead", &["shell"], Schedule::Manual, &[]);
    crate::agents::set_state(
        &clean.dir,
        "desk-lead",
        crate::bots::lifecycle::AgentState::Archived,
    )
    .expect("archive");
    let error = install(&clean.conversations, &package, &digest).expect_err("refused");
    assert_eq!((error.status, error.code), (409, "bot_exists"));
    assert!(crate::bots::lifecycle::is_archived(&clean.dir, "desk-lead").expect("state"));
    let kept = crate::bots::config::load_optional(&clean.dir, "desk-lead")
        .expect("load")
        .expect("config");
    assert_eq!(kept.tools, vec!["shell".to_string()]);
    assert_eq!(kept.origin.kind, crate::bots::origin::OriginKind::User);
}
