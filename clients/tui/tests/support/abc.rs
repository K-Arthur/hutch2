//! Builders shared by the agents, bots and conversations tests.
use super::base_app;
use super::t3::{drain, wired};
use hutch_tui::abc::model::{AgentRow, Conversation, Message, Participant};
use hutch_tui::abc::{AbcCommand, AbcEvent};
use hutch_tui::app::{App, Screen};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::ui;
use serde_json::{Value, json};

pub fn agent(id: &str, name: &str) -> AgentRow {
    AgentRow {
        id: id.into(),
        name: name.into(),
        state: "active".into(),
        ..AgentRow::default()
    }
}

pub fn abc(rx: &std::sync::mpsc::Receiver<WorkerCommand>) -> Vec<AbcCommand> {
    drain(rx)
        .into_iter()
        .filter_map(|command| match command {
            WorkerCommand::Abc(command) => Some(command),
            _ => None,
        })
        .collect()
}

pub fn group() -> Conversation {
    Conversation {
        id: "c-1".into(),
        kind: "group".into(),
        title: "Trip to Lisbon".into(),
        lead_agent_id: Some("scout".into()),
        mention_rule: "lead".into(),
        participants: ["scout", "ledger", "keeper"]
            .iter()
            .enumerate()
            .map(|(index, id)| Participant {
                kind: "agent".into(),
                id: (*id).into(),
                role: if index == 0 {
                    "lead".into()
                } else {
                    "member".into()
                },
            })
            .collect(),
        conv_seq: 4,
        message_count: 2,
        ..Conversation::default()
    }
}

pub fn message(id: &str, seq: u64, author: &str, text: &str) -> Message {
    let mut message = Message {
        id: id.into(),
        conv_seq: seq,
        text: text.into(),
        ..Message::default()
    };
    message.author.kind = if author == "user" {
        "user".into()
    } else {
        "agent".into()
    };
    message.author.id = (author != "user").then(|| author.to_string());
    message
}

/// The app with three agents and the group open.
pub fn open_group() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(120, 40);
    app.work.abc.agents = vec![
        agent("scout", "Scout"),
        agent("ledger", "Ledger"),
        agent("keeper", "Keeper"),
    ];
    app.open_conversation("c-1", Screen::Conversations);
    let messages = vec![
        message("m-1", 1, "user", "Find flights"),
        message("m-2", 3, "scout", "Two flights fit"),
    ];
    app.update(AppEvent::Abc(AbcEvent::Opened {
        id: "c-1".into(),
        result: Ok((group(), messages)),
    }));
    drain(&rx);
    (app, rx)
}

pub fn record(kind: &str, seq: u64, payload: Value) -> Value {
    let mut payload = payload;
    payload["conversation_id"] = json!("c-1");
    payload["conv_seq"] = json!(seq);
    json!({ "type": kind, "occurred_at": "2026-12-27T09:41:00Z", "payload": payload })
}

pub fn screen_text(app: &App, width: usize, height: usize) -> String {
    let buffer = ui::render(app, width, height);
    let lines = buffer.lines();
    assert_eq!(lines.len(), height);
    for line in &lines {
        assert_eq!(line.chars().count(), width, "row width: {line}");
    }
    lines.join("\n")
}
