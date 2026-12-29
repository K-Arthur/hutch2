//! The terminal's agents, bots and conversations against a real daemon on
//! the pinned ZeroClaw engine and the scripted stub model. Not part of the
//! normal suite: start `desktop_e2e_host` (hutch-daemon tests) and run
//! `HUTCH_E2E_HOST_FILE=/tmp/e2e.json cargo test -p hutch-tui --test abc_real -- --ignored`.
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::abc::{Dialog, FormPurpose};
use hutch_tui::app::{App, Screen};
use hutch_tui::channel::DaemonClient;
use hutch_tui::events::{AppEvent, InputEvent};
use hutch_tui::ui;
use serde_json::Value;

fn press(app: &mut App, code: KeyCode) {
    app.handle_input(InputEvent::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

fn type_text(app: &mut App, text: &str) {
    text.chars().for_each(|ch| press(app, KeyCode::Char(ch)));
}

/// Feeds the worker's answers to the app until `done` holds.
fn pump(app: &mut App, rx: &Receiver<AppEvent>, what: &str, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(90);
    while !done(app) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}; notice: {:?}; bots: {:?}; agents: {:?}; error: {:?}",
            app.notice,
            app.bots
                .iter()
                .map(|bot| bot.id.as_str())
                .collect::<Vec<_>>(),
            app.work
                .abc
                .agents
                .iter()
                .map(|agent| agent.id.as_str())
                .collect::<Vec<_>>(),
            app.work.abc.agents_error
        );
        if let Ok(event) = rx.recv_timeout(Duration::from_millis(100)) {
            app.update(event);
        }
    }
}

fn notice_has(app: &App, words: &str) -> bool {
    app.notice
        .as_deref()
        .is_some_and(|notice| notice.contains(words))
}

fn agent_replies(app: &App) -> Vec<String> {
    app.work.abc.open.as_ref().map_or(Vec::new(), |open| {
        open.messages
            .iter()
            .filter(|message| message.author.kind == "agent")
            .map(|message| message.text.clone())
            .collect()
    })
}

fn select_bot(app: &mut App, id: &str) {
    app.work.roster_selected = app.bots.iter().position(|bot| bot.id == id).expect(id);
}

fn connect() -> (App, Receiver<AppEvent>, std::path::PathBuf) {
    let file = std::env::var("HUTCH_E2E_HOST_FILE").expect("HUTCH_E2E_HOST_FILE");
    let info: Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("host file")).expect("json");
    let client = DaemonClient::from_url(
        info["url"].as_str().unwrap(),
        info["token"].as_str().unwrap(),
    )
    .expect("client");
    let (tx, rx) = mpsc::channel();
    let worker = hutch_tui::worker::spawn_worker(client, tx);
    let mut app = App::new(true);
    app.channel_connected = true;
    app.set_viewport(120, 40);
    worker
        .send(hutch_tui::events::WorkerCommand::RefreshAll)
        .expect("worker");
    app.worker_tx = Some(worker);
    let dir = std::path::PathBuf::from(format!("{file}.tui"));
    std::fs::create_dir_all(&dir).expect("scratch dir");
    (app, rx, dir)
}

fn roster_part(app: &mut App, rx: &Receiver<AppEvent>) {
    app.open_assistants(None);
    pump(app, rx, "alpha and beta", |app| {
        ["alpha", "beta"]
            .iter()
            .all(|id| app.bots.iter().any(|bot| bot.id == *id) && app.work.abc.agent(id).is_some())
    });
    select_bot(app, "alpha");
    press(app, KeyCode::Char('d'));
    press(app, KeyCode::Enter);
    pump(app, rx, "the duplicate", |app| {
        notice_has(app, "duplicated") && app.bots.iter().any(|bot| bot.id == "alpha-copy")
    });
    select_bot(app, "alpha-copy");
    press(app, KeyCode::Char('x'));
    press(app, KeyCode::Char('y'));
    pump(app, rx, "the archive", |app| notice_has(app, "archived"));
    press(app, KeyCode::Char('v'));
    pump(app, rx, "the archived list", |app| {
        app.work
            .abc
            .archived_agents
            .iter()
            .any(|agent| agent.id == "alpha-copy")
    });
    let frame = ui::render(app, 120, 40).lines().join("\n");
    assert!(frame.contains("Archived agents"), "{frame}");
    app.work.abc.archived_selected = app
        .work
        .abc
        .archived_agents
        .iter()
        .position(|a| a.id == "alpha-copy")
        .unwrap();
    press(app, KeyCode::Char('r'));
    pump(app, rx, "the restore", |app| notice_has(app, "restored"));
    press(app, KeyCode::Char('v'));
    press(app, KeyCode::Char('t'));
    pump(
        app,
        rx,
        "the templates",
        |app| matches!(&app.work.abc.dialog, Some(Dialog::Pick(pick)) if !pick.items.is_empty()),
    );
    press(app, KeyCode::Enter);
    pump(app, rx, "the template agent", |app| {
        notice_has(app, "added")
    });
}

fn loaded(app: &App) -> bool {
    app.work
        .abc
        .editor
        .as_ref()
        .is_some_and(|editor| editor.original.is_some())
}

fn instructions_part(app: &mut App, rx: &Receiver<AppEvent>) {
    app.open_assistants(None);
    pump(app, rx, "the roster", |app| {
        app.bots.iter().any(|bot| bot.id == "alpha")
    });
    select_bot(app, "alpha");
    press(app, KeyCode::Char('e'));
    pump(app, rx, "alpha's instructions", loaded);
    app.handle_input(InputEvent::Key(KeyEvent::new(
        KeyCode::End,
        KeyModifiers::CONTROL,
    )));
    press(app, KeyCode::Enter);
    type_text(app, "Answer in one line.");
    press(app, KeyCode::Tab);
    let at = {
        let editor = app.work.abc.editor.as_ref().unwrap();
        let choices = editor.choices(&app.work.abc.agents);
        choices
            .iter()
            .position(|choice| choice.id == "beta")
            .expect("beta")
    };
    app.work.abc.editor.as_mut().unwrap().selected = at;
    press(app, KeyCode::Char(' '));
    app.handle_input(InputEvent::Key(KeyEvent::new(
        KeyCode::Char('s'),
        KeyModifiers::CONTROL,
    )));
    pump(app, rx, "the save", |app| {
        notice_has(app, "saved") || notice_has(app, "refused")
    });
    assert!(app.work.abc.editor.is_none(), "{:?}", app.work.abc.editor);
    press(app, KeyCode::Char('e'));
    pump(app, rx, "alpha read again", loaded);
    let editor = app.work.abc.editor.as_ref().unwrap();
    assert!(
        editor.persona.content.ends_with("\nAnswer in one line."),
        "{:?}",
        editor.persona.content
    );
    assert_eq!(editor.delegates, ["beta"]);
    eprintln!(
        "instructions after a save and a fresh read:\n{}",
        ui::render(app, 120, 40).lines().join("\n")
    );
    press(app, KeyCode::Esc);
}

fn group_part(app: &mut App, rx: &Receiver<AppEvent>) {
    app.open_conversations();
    pump(app, rx, "the list", |app| {
        !app.work.abc.conversations_loading && app.work.abc.agent("beta").is_some()
    });
    press(app, KeyCode::Char('g'));
    for id in ["alpha", "beta"] {
        let Some(Dialog::Pick(pick)) = &app.work.abc.dialog else {
            panic!("no pick")
        };
        let at = pick.items.iter().position(|item| item.id == id).expect(id);
        if let Some(Dialog::Pick(pick)) = app.work.abc.dialog.as_mut() {
            pick.selected = at;
        }
        press(app, KeyCode::Char(' '));
    }
    press(app, KeyCode::Enter);
    pump(app, rx, "the group", |app| {
        app.work
            .abc
            .open
            .as_ref()
            .is_some_and(|open| open.conversation.kind == "group")
    });
    pump(app, rx, "the live stream", |app| {
        app.work
            .abc
            .open
            .as_ref()
            .is_some_and(|open| open.connection == hutch_tui::abc::Connection::Live)
    });
    type_text(app, "RELAY beta");
    press(app, KeyCode::Enter);
    pump(app, rx, "two replies", |app| agent_replies(app).len() >= 2);
    let replies = agent_replies(app);
    assert_eq!(replies[0], "PASSING TO @beta");
    assert!(replies[1].starts_with("ACK"), "{replies:?}");
    eprintln!("group replies through the engine: {replies:?}");
    let frame = ui::render(app, 120, 40).lines().join("\n");
    assert!(frame.contains("PASSING TO @beta"), "{frame}");
}

fn handoff_part(app: &mut App, rx: &Receiver<AppEvent>) {
    app.handle_input(InputEvent::Key(KeyEvent::new(
        KeyCode::Up,
        KeyModifiers::ALT,
    )));
    press(app, KeyCode::Char(' '));
    type_text(app, "/handoff @beta summarise this");
    press(app, KeyCode::Enter);
    pump(app, rx, "the job", |app| {
        app.work
            .abc
            .open
            .as_ref()
            .is_some_and(|open| open.conversation.kind == "job" && open.handoff.is_some())
    });
    pump(app, rx, "the job's reply", |app| {
        agent_replies(app)
            .iter()
            .any(|text| text.starts_with("ACK"))
    });
    let frame = ui::render(app, 120, 40).lines().join("\n");
    assert!(frame.contains("HANDED OFF FROM"), "{frame}");
    eprintln!("job conversation frame:\n{frame}");
}

fn package_part(app: &mut App, rx: &Receiver<AppEvent>, dir: &std::path::Path) {
    app.open_packages();
    pump(app, rx, "the package list", |app| {
        app.work.abc.agent("beta").is_some()
    });
    press(app, KeyCode::Char('e'));
    for id in ["alpha", "beta"] {
        if let Some(Dialog::Pick(pick)) = app.work.abc.dialog.as_mut() {
            pick.selected = pick.items.iter().position(|item| item.id == id).expect(id);
        }
        press(app, KeyCode::Char(' '));
    }
    press(app, KeyCode::Enter);
    let path = dir.join(format!("pair-{}.hutchbot", std::process::id()));
    match app.work.abc.dialog.as_mut() {
        Some(Dialog::Form(form)) if matches!(form.purpose, FormPurpose::Export { .. }) => {
            form.fields[0].1 = "pair".into();
            form.fields[1].1 = "Pair".into();
            form.fields[3].1 = path.display().to_string();
        }
        other => panic!("no export form: {other:?}"),
    }
    press(app, KeyCode::Enter);
    pump(app, rx, "the export", |app| {
        notice_has(app, "signed and saved")
    });
    assert!(path.exists());
    press(app, KeyCode::Char('i'));
    type_text(app, &path.display().to_string());
    press(app, KeyCode::Enter);
    pump(app, rx, "the review", |app| {
        matches!(app.work.abc.dialog, Some(Dialog::Review { .. }))
    });
    let frame = ui::render(app, 120, 40).lines().join("\n");
    assert!(
        frame.contains("Install Pair 1.0.0?") && frame.contains("signature checked"),
        "{frame}"
    );
    press(app, KeyCode::Char('y'));
    pump(app, rx, "the install", |app| {
        app.work
            .abc
            .packages
            .iter()
            .any(|package| package.package_id == "pair")
    });
}

fn direct_part(app: &mut App, rx: &Receiver<AppEvent>) {
    app.open_assistants(None);
    pump(app, rx, "the roster", |app| {
        app.screen == Screen::Assistants && app.bots.iter().any(|bot| bot.id == "beta")
    });
    select_bot(app, "beta");
    press(app, KeyCode::Char('m'));
    pump(app, rx, "the direct conversation", |app| {
        app.work
            .abc
            .open
            .as_ref()
            .is_some_and(|open| open.conversation.kind == "dm")
    });
    pump(app, rx, "the live stream", |app| {
        app.work
            .abc
            .open
            .as_ref()
            .is_some_and(|open| open.connection == hutch_tui::abc::Connection::Live)
    });
    type_text(app, "hello from the terminal");
    press(app, KeyCode::Enter);
    pump(app, rx, "beta's reply", |app| {
        agent_replies(app)
            .iter()
            .any(|text| text.starts_with("ACK"))
    });
    eprintln!("direct reply through the engine: {:?}", agent_replies(app));
}

#[test]
#[ignore = "needs a real daemon: run desktop_e2e_host and set HUTCH_E2E_HOST_FILE"]
fn agents_bots_and_conversations_work_end_to_end_in_the_terminal() {
    let (mut app, rx, dir) = connect();
    roster_part(&mut app, &rx);
    instructions_part(&mut app, &rx);
    group_part(&mut app, &rx);
    handoff_part(&mut app, &rx);
    package_part(&mut app, &rx, &dir);
    direct_part(&mut app, &rx);
}
