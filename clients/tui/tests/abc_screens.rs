//! Agents, bots and conversations in the terminal (design section 11): the
//! keys send the right commands, answers land on the right screen, records
//! apply once, and every screen draws a clean frame.
mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::abc::model::{Conversation, Review};
use hutch_tui::abc::{AbcCommand, AbcEvent, Dialog};
use hutch_tui::app::Screen;
use hutch_tui::events::AppEvent;
use hutch_tui::model::Problem;
use serde_json::json;
use support::abc::*;
use support::t3::{bot_view, drain, press, press_mod, type_text, wired};
use support::*;

#[test]
fn opening_a_conversation_watches_it_from_its_last_record() {
    let (mut app, rx) = wired(base_app());
    app.open_conversation("c-1", Screen::Conversations);
    assert!(matches!(abc(&rx).as_slice(), [AbcCommand::Open { id }] if id == "c-1"));
    app.update(AppEvent::Abc(AbcEvent::Opened {
        id: "c-1".into(),
        result: Ok((group(), Vec::new())),
    }));
    let sent = abc(&rx);
    assert!(
        matches!(sent.as_slice(), [AbcCommand::Watch { id, after: 4 }] if id == "c-1"),
        "{sent:?}"
    );
}

#[test]
fn a_record_is_applied_once_whatever_order_and_repeats_arrive_in() {
    let (mut app, _rx) = open_group();
    let posted = record(
        "message.posted",
        5,
        json!({
            "message_id": "m-3", "author": {"kind": "agent", "id": "ledger"},
            "content": [{"type": "text", "text": "Receipts checked"}], "mentions": [], "in_reply_to": null, "run_id": "r-9"
        }),
    );
    for _ in 0..2 {
        app.update(AppEvent::Abc(AbcEvent::Record {
            id: "c-1".into(),
            record: posted.clone(),
        }));
    }
    // A late record from before the open changes nothing.
    let late = record(
        "message.posted",
        2,
        json!({
            "message_id": "m-old", "author": {"kind": "user", "id": null},
            "content": [{"type": "text", "text": "old"}], "mentions": [], "in_reply_to": null, "run_id": null
        }),
    );
    app.update(AppEvent::Abc(AbcEvent::Record {
        id: "c-1".into(),
        record: late,
    }));
    let open = app.work.abc.open.as_ref().expect("open");
    let ids: Vec<&str> = open.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["m-1", "m-2", "m-3"]);
    assert_eq!(open.seq, 5);
}

#[test]
fn turns_show_while_open_and_esc_stops_them() {
    let (mut app, rx) = open_group();
    let queued = record(
        "turn.queued",
        5,
        json!({"turn_id": "t-1", "agent_id": "ledger", "message_id": "m-2"}),
    );
    let started = record(
        "turn.started",
        6,
        json!({"turn_id": "t-1", "agent_id": "ledger", "run_id": "r-9"}),
    );
    for record in [queued, started] {
        app.update(AppEvent::Abc(AbcEvent::Record {
            id: "c-1".into(),
            record,
        }));
    }
    let tool = json!({"type": "tool.proposed", "run_id": "r-9", "payload": {"tool_call_id": "tc-1", "tool_name": "file.read", "status": "running"}});
    app.update(AppEvent::Abc(AbcEvent::RunRecord {
        id: "c-1".into(),
        record: tool,
    }));
    let frame = screen_text(&app, 120, 40);
    assert!(frame.contains("Ledger is working · run r-9"), "{frame}");
    assert!(frame.contains("file.read · running"), "{frame}");
    press(&mut app, KeyCode::Esc);
    assert!(matches!(abc(&rx).as_slice(), [AbcCommand::Cancel { id, .. }] if id == "c-1"));
    let ended = record(
        "turn.ended",
        7,
        json!({"turn_id": "t-1", "agent_id": "ledger", "run_id": "r-9", "stop_reason": "cancelled"}),
    );
    app.update(AppEvent::Abc(AbcEvent::Record {
        id: "c-1".into(),
        record: ended,
    }));
    assert!(
        app.work
            .abc
            .open
            .as_ref()
            .unwrap()
            .conversation
            .open_turns
            .is_empty()
    );
}

#[test]
fn a_refused_message_keeps_its_text_and_says_why() {
    let (mut app, rx) = open_group();
    type_text(&mut app, "check the receipts");
    press(&mut app, KeyCode::Enter);
    let sent = abc(&rx);
    assert!(
        matches!(sent.as_slice(), [AbcCommand::Post { text, .. }] if text == "check the receipts"),
        "{sent:?}"
    );
    let refused = Problem::new(
        429,
        "turn_queue_full",
        "ledger already has 20 turns waiting here",
    );
    app.update(AppEvent::Abc(AbcEvent::Posted {
        id: "c-1".into(),
        text: "check the receipts".into(),
        result: Err(refused),
    }));
    let open = app.work.abc.open.as_ref().unwrap();
    assert_eq!(open.draft, "check the receipts");
    assert!(
        screen_text(&app, 120, 40).contains("not sent: ledger already has 20 turns waiting here")
    );
    app.update(AppEvent::Abc(AbcEvent::Posted {
        id: "c-1".into(),
        text: "check the receipts".into(),
        result: Ok(json!({})),
    }));
    assert!(app.work.abc.open.as_ref().unwrap().draft.is_empty());
}

#[test]
fn the_member_menu_offers_only_members_and_inserts_the_id() {
    let (mut app, _rx) = open_group();
    app.work.abc.agents.push(agent("main", "Main"));
    type_text(&mut app, "ask @le");
    let frame = screen_text(&app, 120, 40);
    assert!(frame.contains("ADDRESS A MEMBER"), "{frame}");
    assert!(
        frame.contains("@ledger") && !frame.contains("@main"),
        "{frame}"
    );
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.work.abc.open.as_ref().unwrap().draft, "ask @ledger ");
}

#[test]
fn marked_messages_travel_with_a_handoff_and_the_job_opens() {
    let (mut app, rx) = open_group();
    press_mod(&mut app, KeyCode::Up, KeyModifiers::ALT);
    press(&mut app, KeyCode::Char(' '));
    type_text(&mut app, "/handoff @Keeper book the cheaper flight");
    press(&mut app, KeyCode::Enter);
    let sent = abc(&rx);
    let [AbcCommand::Handoff { id, body, .. }] = sent.as_slice() else {
        panic!("{sent:?}")
    };
    assert_eq!(id, "c-1");
    assert_eq!(body["agent_id"], "keeper");
    assert_eq!(body["task"], "book the cheaper flight");
    assert_eq!(body["item_ids"], json!(["m-2"]));
    let job = Conversation {
        id: "c-job".into(),
        kind: "job".into(),
        title: "Job".into(),
        parent_id: Some("c-1".into()),
        ..Conversation::default()
    };
    let handed: hutch_tui::abc::model::HandedOff = serde_json::from_value(json!({
        "conversation": {"id": "c-job"}, "handoff": {"from_chat": "Trip to Lisbon", "to_bot": "keeper", "task": "book", "items": [{"id": "m-2", "label": "Scout: Two flights fit"}]}
    })).unwrap();
    app.update(AppEvent::Abc(AbcEvent::HandedOff(Ok(handed))));
    assert!(
        matches!(abc(&rx).as_slice(), [AbcCommand::Unwatch, AbcCommand::Open { id }] if id == "c-job")
    );
    app.update(AppEvent::Abc(AbcEvent::Opened {
        id: "c-job".into(),
        result: Ok((job, Vec::new())),
    }));
    let frame = screen_text(&app, 120, 40);
    assert!(frame.contains("HANDED OFF FROM TRIP TO LISBON"), "{frame}");
    assert!(frame.contains("Scout: Two flights fit"), "{frame}");
}

#[test]
fn slash_actions_change_the_group_through_its_routes() {
    let (mut app, rx) = open_group();
    for (typed, expect) in [
        ("/add @main", "add"),
        ("/lead @ledger", "lead"),
        ("/answers mentions", "rule"),
    ] {
        app.work.abc.agents.push(agent("main", "Main"));
        type_text(&mut app, typed);
        press(&mut app, KeyCode::Enter);
        let sent = abc(&rx);
        match (expect, sent.as_slice()) {
            ("add", [AbcCommand::AddMember { agent_id, .. }]) => assert_eq!(agent_id, "main"),
            ("lead", [AbcCommand::Patch { patch, .. }]) => {
                assert_eq!(patch["lead_agent_id"], "ledger")
            }
            ("rule", [AbcCommand::Patch { patch, .. }]) => {
                assert_eq!(patch["mention_rule"], "mentions_only")
            }
            other => panic!("{typed}: {other:?}"),
        }
        assert!(app.work.abc.open.as_ref().unwrap().draft.is_empty());
    }
}

#[test]
fn the_roster_archives_after_a_yes_and_never_the_main_agent() {
    let (mut app, rx) = wired(base_app());
    app.bots = vec![
        app.main_bot.clone().unwrap(),
        bot_view("scout", "Scout", "Hopper Hare", true),
    ];
    app.open_assistants(None);
    drain(&rx);
    press(&mut app, KeyCode::Char('x'));
    assert!(
        app.work.abc.dialog.is_none(),
        "the main agent gets no archive question"
    );
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('x'));
    assert!(matches!(app.work.abc.dialog, Some(Dialog::Confirm { .. })));
    press(&mut app, KeyCode::Char('y'));
    let sent = abc(&rx);
    assert!(
        matches!(sent.as_slice(), [AbcCommand::SetAgentState { id, state, .. }] if id == "scout" && state == "archived"),
        "{sent:?}"
    );
}

#[test]
fn a_new_group_needs_two_agents_and_the_first_one_leads() {
    let (mut app, rx) = wired(base_app());
    app.work.abc.agents = vec![agent("scout", "Scout"), agent("ledger", "Ledger")];
    app.open_conversations();
    drain(&rx);
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Enter);
    assert!(abc(&rx).is_empty(), "one agent is not a group");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Char('m'));
    press(&mut app, KeyCode::Enter);
    let sent = abc(&rx);
    let [AbcCommand::CreateConversation { body, .. }] = sent.as_slice() else {
        panic!("{sent:?}")
    };
    assert_eq!(body["lead_agent_id"], "scout");
    assert_eq!(body["member_ids"], json!(["ledger"]));
    assert_eq!(body["mention_rule"], "mentions_only");
}

#[test]
fn a_package_is_reviewed_before_it_installs_with_the_reviewed_digest() {
    let (mut app, rx) = wired(base_app());
    app.open_packages();
    drain(&rx);
    press(&mut app, KeyCode::Char('i'));
    type_text(&mut app, "/tmp/kit.hutchbot");
    press(&mut app, KeyCode::Enter);
    let sent = abc(&rx);
    assert!(
        matches!(sent.as_slice(), [AbcCommand::ReviewFile { path }] if path.to_str() == Some("/tmp/kit.hutchbot")),
        "{sent:?}"
    );
    let review = Review {
        package_id: "kit".into(),
        name: "Kit".into(),
        version: "1.0.0".into(),
        digest: "ab".repeat(32),
        action: "install".into(),
        ..Review::default()
    };
    app.update(AppEvent::Abc(AbcEvent::Reviewed(Ok((
        json!({"format": "hutch.bot-package"}),
        review,
    )))));
    let frame = screen_text(&app, 120, 40);
    assert!(frame.contains("Install Kit 1.0.0?"), "{frame}");
    press(&mut app, KeyCode::Char('y'));
    let sent = abc(&rx);
    assert!(
        matches!(sent.as_slice(), [AbcCommand::Install { digest, .. }] if digest == &"ab".repeat(32)),
        "{sent:?}"
    );
}

#[test]
fn every_new_screen_draws_a_clean_frame_large_and_compact() {
    let (mut app, _rx) = open_group();
    app.work.abc.conversations = vec![group()];
    for (width, height) in [(120, 40), (80, 24)] {
        for screen in [
            Screen::Conversation,
            Screen::Conversations,
            Screen::BotPackages,
            Screen::Assistants,
        ] {
            app.screen = screen;
            let frame = screen_text(&app, width, height);
            assert!(!frame.trim().is_empty());
        }
    }
    app.screen = Screen::Conversations;
    let frame = screen_text(&app, 120, 40);
    assert!(
        frame.contains("Trip to Lisbon · group") && frame.contains("Scout leads · Ledger, Keeper"),
        "{frame}"
    );
}
