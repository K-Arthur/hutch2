use std::sync::mpsc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::app::{App, Focus, Overlay, Screen, SetupMode};
use hutch_tui::events::{InputEvent, WorkerCommand};
use hutch_tui::model::{
    BotView, DaemonStatus, RunSummary, SetupProvider, SetupView, SetupWorkspace,
};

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
        WorkerCommand::SendPrompt { prompt, bot_id, .. } => {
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
            zdr: false,
            persistent: false,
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
fn first_run_pastes_a_masked_key_and_switches_provider() {
    let (mut app, rx) = test_app();
    app.screen = Screen::FirstRun;
    app.main_bot = Some(BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        ..Default::default()
    });
    app.setup = Some(SetupView::default());
    app.handle_input(InputEvent::Key(key(KeyCode::Char('a'))));
    assert_eq!(app.setup_mode, SetupMode::ProviderKey);
    for character in "sk-test-123".chars() {
        app.handle_input(InputEvent::Key(key(KeyCode::Char(character))));
    }
    assert_eq!(app.setup_input, "sk-test-123");
    app.handle_input(InputEvent::Key(key(KeyCode::Tab)));
    assert_eq!(app.setup_provider_index, 1);
    assert!(app.setup_input.is_empty());
    for character in "sk-anthropic".chars() {
        app.handle_input(InputEvent::Key(key(KeyCode::Char(character))));
    }
    app.handle_input(InputEvent::Key(key(KeyCode::Enter)));
    match rx.try_recv().expect("command") {
        WorkerCommand::ConnectProviderKey { provider, key } => {
            assert_eq!(provider, "anthropic");
            assert_eq!(key, "sk-anthropic");
        }
        _ => panic!("expected ConnectProviderKey"),
    }
    assert!(app.setup_input.is_empty(), "the key stayed in the input");
    assert!(
        app.rename_input.is_empty(),
        "the key reached the name field"
    );
}

#[test]
fn first_run_plan_key_shortcut_starts_on_opencode_go_and_tab_reaches_commandcode() {
    let (mut app, _rx) = test_app();
    app.screen = Screen::FirstRun;
    app.main_bot = Some(BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        ..Default::default()
    });
    app.setup = Some(SetupView::default());
    app.handle_input(InputEvent::Key(key(KeyCode::Char('b'))));
    assert_eq!(app.setup_mode, SetupMode::ProviderKey);
    assert_eq!(app.setup_provider().0, "opencode-go");
    app.handle_input(InputEvent::Key(key(KeyCode::Tab)));
    assert_eq!(app.setup_provider().0, "commandcode");
}

#[test]
fn first_run_sets_a_workspace_and_scans_local_models() {
    let (mut app, rx) = test_app();
    app.screen = Screen::FirstRun;
    app.main_bot = Some(BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        ..Default::default()
    });
    app.setup = Some(SetupView::default());
    app.handle_input(InputEvent::Key(key(KeyCode::Char('w'))));
    assert_eq!(app.setup_mode, SetupMode::Workspace);
    for character in "/home/me/notes".chars() {
        app.handle_input(InputEvent::Key(key(KeyCode::Char(character))));
    }
    app.handle_input(InputEvent::Key(key(KeyCode::Enter)));
    match rx.try_recv().expect("command") {
        WorkerCommand::SetWorkspace { path } => assert_eq!(path, "/home/me/notes"),
        _ => panic!("expected SetWorkspace"),
    }
    assert!(app.setup_input.is_empty());

    app.handle_input(InputEvent::Key(key(KeyCode::Char('c'))));
    assert_eq!(app.setup_mode, SetupMode::Local);
    match rx.try_recv().expect("command") {
        WorkerCommand::ProbeLocalModel { provider } => assert_eq!(provider, "ollama"),
        _ => panic!("expected ProbeLocalModel"),
    }
}

#[test]
fn first_run_creates_the_main_bot_and_starts_the_engine() {
    let (mut app, rx) = test_app();
    app.screen = Screen::FirstRun;
    app.main_bot = Some(BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        ..Default::default()
    });
    app.setup = Some(SetupView {
        setup_complete: false,
        provider: SetupProvider {
            connected: true,
            provider: Some("ollama".into()),
            model: Some("tiny:latest".into()),
            ..Default::default()
        },
        workspace: SetupWorkspace {
            path: Some("/home/me/notes".into()),
            exists: true,
        },
        ..SetupView::default()
    });
    for character in "Miles".chars() {
        app.handle_input(InputEvent::Key(key(KeyCode::Char(character))));
    }
    app.handle_input(InputEvent::Key(key(KeyCode::Enter)));
    match rx.try_recv().expect("command") {
        WorkerCommand::CreateMainBot { name } => assert_eq!(name, "Miles"),
        _ => panic!("expected CreateMainBot"),
    }

    app.status = Some(DaemonStatus {
        state: "stopped".into(),
        word: "Engine stopped".into(),
        intended: "stopped".into(),
        ..DaemonStatus::default()
    });
    app.handle_input(InputEvent::Key(key(KeyCode::Char('s'))));
    assert!(matches!(rx.try_recv(), Ok(WorkerCommand::StartDaemon)));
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
