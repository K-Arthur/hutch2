use std::sync::mpsc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::app::{App, Focus, Overlay, Screen};
use hutch_tui::events::{InputEvent, WorkerCommand};
use hutch_tui::model::{BotView, DaemonStatus, RunSummary};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn key_mod(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

fn test_app() -> (App, mpsc::Receiver<WorkerCommand>) {
    let (tx, rx) = mpsc::channel();
    let mut app = App::new(true);
    app.worker_tx = Some(tx);
    app.channel_connected = true;
    app.main_bot = Some(BotView {
        id: "default".into(),
        configured: true,
        name: "Hutch".into(),
        workspace: None,
        model: None,
        ..Default::default()
    });
    app.screen = Screen::Start;
    app.focus = Focus::Composer;
    (app, rx)
}

#[test]
fn enter_sends_from_start_and_switches_to_chat() {
    let (mut app, rx) = test_app();
    app.composer = "hello world".into();
    app.handle_input(InputEvent::Key(key(KeyCode::Enter)));
    match rx.try_recv().expect("command") {
        WorkerCommand::SendPrompt { prompt, bot_id } => {
            assert_eq!(prompt, "hello world");
            assert_eq!(bot_id, "default");
        }
        _ => panic!("expected SendPrompt"),
    }
    assert_eq!(app.screen, Screen::Chat);
    assert_eq!(app.chat_prompt, "hello world");
    assert!(app.composer.is_empty());
    assert!(app.sending);
}

#[test]
fn esc_stops_an_active_run_without_showing_it_done() {
    let (mut app, rx) = test_app();
    app.screen = Screen::Chat;
    app.current_run = Some(RunSummary {
        id: "run-1".into(),
        state: "running".into(),
        terminal: false,
        prompt: "hello".into(),
        ..RunSummary::default()
    });
    app.handle_input(InputEvent::Key(key(KeyCode::Esc)));
    assert!(app.cancel_requested);
    match rx.try_recv().expect("command") {
        WorkerCommand::CancelRun { run_id } => assert_eq!(run_id, "run-1"),
        _ => panic!("expected CancelRun"),
    }
    assert_eq!(
        app.current_run.as_ref().map(|run| run.state.as_str()),
        Some("running")
    );
}

#[test]
fn stopped_start_screen_enter_starts_daemon() {
    let (mut app, rx) = test_app();
    app.status = Some(DaemonStatus {
        state: "stopped".into(),
        word: "Engine stopped".into(),
        intended: "stopped".into(),
        ..DaemonStatus::default()
    });
    app.focus = Focus::StartAction;
    app.handle_input(InputEvent::Key(key(KeyCode::Enter)));
    assert!(matches!(rx.try_recv(), Ok(WorkerCommand::StartDaemon)));
}

#[test]
fn first_run_esc_backs_out_and_rename_uses_the_bot_channel() {
    let (mut app, rx) = test_app();
    app.screen = Screen::FirstRun;
    app.main_bot = Some(BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        workspace: None,
        model: None,
        ..Default::default()
    });
    app.handle_input(InputEvent::Key(key(KeyCode::Esc)));
    assert_eq!(app.screen, Screen::Start);
    app.screen = Screen::FirstRun;
    app.main_bot = Some(BotView {
        id: "default".into(),
        configured: true,
        name: "Hutch".into(),
        workspace: None,
        model: Some(hutch_tui::model::BotModel {
            provider: Some("openrouter".into()),
            model: Some("deepseek-v4-flash".into()),
        }),
        ..Default::default()
    });
    app.rename_input = "Miles".into();
    app.handle_input(InputEvent::Key(key(KeyCode::Enter)));
    match rx.try_recv().expect("command") {
        WorkerCommand::RenameBot { bot_id, name } => {
            assert_eq!(bot_id, "default");
            assert_eq!(name, "Miles");
        }
        _ => panic!("expected RenameBot"),
    }
}

#[test]
fn overlays_theme_and_quit_rules_follow_the_spec() {
    let (mut app, _rx) = test_app();
    let before = app.theme().name.to_string();
    app.handle_input(InputEvent::Key(key_mod(
        KeyCode::Char('T'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    )));
    assert_ne!(app.theme().name, before);
    app.handle_input(InputEvent::Key(key_mod(
        KeyCode::Char('k'),
        KeyModifiers::CONTROL,
    )));
    assert!(matches!(app.overlay, Overlay::Palette { .. }));
    app.handle_input(InputEvent::Key(key(KeyCode::Esc)));
    assert_eq!(app.overlay, Overlay::None);
    app.handle_input(InputEvent::Key(key(KeyCode::Esc)));
    assert!(!app.quit_requested);
    app.handle_input(InputEvent::Key(key_mod(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
    )));
    assert!(app.quit_armed);
    assert!(!app.quit_requested);
    app.handle_input(InputEvent::Key(key_mod(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
    )));
    assert!(app.quit_requested);
}
