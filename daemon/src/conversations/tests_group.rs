use std::path::Path;

use crate::bots::config::{BotConfig, MemoryConfig, Schedule, save};
use crate::bots::origin::Origin;
use crate::json::Json;

use super::mentions::{Member, mentions};
use super::ops::CreateRequest;
use super::tests::{Setup, end, messages, setup, user};

fn agent(app_data: &Path, id: &str, name: &str) {
    let workspace = app_data.join("ws").join(id);
    std::fs::create_dir_all(&workspace).expect("workspace");
    save(
        app_data,
        &BotConfig {
            id: id.to_string(),
            name: name.to_string(),
            face: "robot".to_string(),
            job_description: format!("{id} work"),
            persona: format!("I am {id}."),
            tools: vec!["file_read".to_string()],
            workspace: workspace.to_string_lossy().into_owned(),
            schedule: Schedule::Manual,
            triggers: Vec::new(),
            memory: MemoryConfig {
                shared_with: Vec::new(),
            },
            origin: Origin::user(),
            delegates: Vec::new(),
            allowed_domains: Vec::new(),
        },
    )
    .expect("save");
}

fn group(setup: &Setup, rule: &str) -> String {
    agent(&setup._dir, "writer", "Writer");
    agent(&setup._dir, "editor", "Copy Editor");
    agent(&setup._dir, "checker", "Checker");
    setup
        .conversations
        .create(CreateRequest {
            kind: "group".to_string(),
            agent_id: "writer".to_string(),
            title: Some("Launch post".to_string()),
            key: None,
            peer: None,
            members: vec!["editor".to_string(), "checker".to_string()],
            mention_rule: Some(rule.to_string()),
        })
        .expect("group")
        .id
}

fn queued(setup: &Setup, id: &str) -> Vec<(String, u64)> {
    setup
        .store
        .conversation_events(id, 0, 500)
        .expect("events")
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("turn.queued"))
        .filter_map(|record| record.get("payload"))
        .map(|payload| {
            (
                payload
                    .get("agent_id")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
                payload.get("round").and_then(Json::as_u64).unwrap_or(0),
            )
        })
        .collect()
}

fn members() -> Vec<Member> {
    vec![
        Member {
            id: "editor".to_string(),
            name: "Copy Editor".to_string(),
        },
        Member {
            id: "notes".to_string(),
            name: "Notes".to_string(),
        },
    ]
}

#[test]
fn mentions_match_ids_and_names_but_not_addresses() {
    assert_eq!(
        mentions("@NOTES then @copy editor, thanks", &members()),
        vec!["notes", "editor"]
    );
    assert!(mentions("mail me at team@notes.com", &members()).is_empty());
    assert!(mentions("@notesy is someone else", &members()).is_empty());
    assert_eq!(mentions("(@editor)", &members()), vec!["editor"]);
}

#[test]
fn a_group_answers_by_mention_falls_back_to_the_lead_and_stops_after_three_rounds() {
    let setup = setup("group-rounds");
    let id = group(&setup, "lead");
    let posted = setup
        .conversations
        .post(&id, user("Draft the post"))
        .expect("post");
    assert_eq!(posted.turns.len(), 1);
    assert_eq!(posted.turns[0].1, "writer", "no mention goes to the lead");
    setup.conversations.dispatch();
    end(
        &setup.store,
        "run-1",
        "Here is a draft. @editor can you tighten it?",
    );
    setup.conversations.settle_finished();
    setup.conversations.dispatch();
    end(
        &setup.store,
        "run-2",
        "Tightened. @checker please check the facts.",
    );
    setup.conversations.settle_finished();
    setup.conversations.dispatch();
    end(&setup.store, "run-3", "One date is wrong. @writer fix it.");
    setup.conversations.settle_finished();
    setup.conversations.dispatch();
    assert_eq!(
        setup.runner.started.lock().expect("started").len(),
        3,
        "the third round's mention starts nothing"
    );
    assert_eq!(
        queued(&setup, &id),
        vec![
            ("writer".to_string(), 1),
            ("editor".to_string(), 2),
            ("checker".to_string(), 3),
        ]
    );
    let last = messages(&setup, &id).pop().expect("note");
    assert_eq!(last.0, "hutch");
    assert!(last.1.contains("3 turns"), "{}", last.1);

    let mentioned = setup
        .conversations
        .post(&id, user("@checker which date?"))
        .expect("post");
    assert_eq!(mentioned.turns[0].1, "checker");
}

#[test]
fn every_group_turn_is_checked_against_the_persons_message() {
    let setup = setup("group-intent");
    let id = group(&setup, "lead");
    let posted = setup
        .conversations
        .post(&id, user("Draft the post"))
        .expect("post");
    setup.conversations.dispatch();
    end(
        &setup.store,
        "run-1",
        "Done. @editor please approve sending it.",
    );
    setup.conversations.settle_finished();
    setup.conversations.dispatch();
    let prompts = setup.runner.prompts.lock().expect("prompts").clone();
    assert_eq!(prompts.len(), 2);
    let origin = prompts[1].1.clone().expect("origin");
    assert_eq!(
        origin,
        format!("conversation:{id}:{}", posted.message_id),
        "the editor's turn keeps the person's message as its origin"
    );
    assert_eq!(
        super::stated_intent(&setup.store, &origin).as_deref(),
        Some("Draft the post"),
        "the agent's words never become the intent"
    );
    assert!(
        prompts[1]
            .0
            .contains("Agent writer: Done. @editor please approve")
    );
    let events = setup
        .store
        .conversation_events(&id, 0, 500)
        .expect("events");
    let reply_id = events
        .iter()
        .filter_map(|record| record.get("payload"))
        .find(|payload| {
            payload
                .get("author")
                .and_then(|a| a.get("kind"))
                .and_then(Json::as_str)
                == Some("agent")
        })
        .and_then(|payload| payload.get("message_id").and_then(Json::as_str))
        .expect("reply id")
        .to_string();
    assert_eq!(
        super::stated_intent(&setup.store, &format!("conversation:{id}:{reply_id}")).as_deref(),
        Some(""),
        "an origin naming an agent's message yields no intent"
    );
}

#[test]
fn a_mentions_only_group_keeps_unaddressed_messages_as_context() {
    let setup = setup("group-context");
    let id = group(&setup, "mentions_only");
    let quiet = setup
        .conversations
        .post(&id, user("Launch is on Friday"))
        .expect("post");
    assert!(quiet.turns.is_empty());
    setup
        .conversations
        .post(&id, user("@editor what day is launch?"))
        .expect("post");
    setup.conversations.dispatch();
    let prompts = setup.runner.prompts.lock().expect("prompts").clone();
    assert_eq!(prompts.len(), 1);
    assert!(
        prompts[0].0.contains("User: Launch is on Friday"),
        "{}",
        prompts[0].0
    );
    assert!(prompts[0].0.contains("Copy Editor (@editor)"));
}

#[test]
fn the_lead_cannot_leave_and_a_leaving_agent_loses_its_waiting_turns() {
    let setup = setup("group-roster");
    let id = group(&setup, "lead");
    let refused = setup
        .conversations
        .remove_agent(&id, "writer")
        .expect_err("lead");
    assert_eq!(refused.code, "lead_cannot_leave");
    setup
        .conversations
        .post(&id, user("@editor one"))
        .expect("post");
    let meta = setup
        .conversations
        .remove_agent(&id, "editor")
        .expect("remove");
    assert_eq!(meta.agents(), vec!["writer", "checker"]);
    assert!(meta.open_turns.is_empty(), "its waiting turn was dropped");
    let meta = setup.conversations.set_lead(&id, "checker").expect("lead");
    assert_eq!(meta.agents()[0], "checker");
    let posted = setup
        .conversations
        .post(&id, user("who answers?"))
        .expect("post");
    assert_eq!(posted.turns[0].1, "checker");
    let refused = setup
        .conversations
        .set_mention_rule(&id, "anyone")
        .expect_err("rule");
    assert_eq!(refused.code, "invalid_mention_rule");
}

#[test]
fn a_group_needs_two_known_agents() {
    let setup = setup("group-roster-size");
    agent(&setup._dir, "writer", "Writer");
    let refused = setup
        .conversations
        .create(CreateRequest {
            kind: "group".to_string(),
            agent_id: "writer".to_string(),
            title: None,
            key: None,
            peer: None,
            members: vec!["writer".to_string()],
            mention_rule: None,
        })
        .expect_err("one agent");
    assert_eq!(refused.code, "invalid_roster");
}
