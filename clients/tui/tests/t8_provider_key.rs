mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::{App, Overlay};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::ConnectResult;
use hutch_tui::ui;
use support::t3::*;
use support::t5::*;
use support::*;

fn provider_key_app() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = wired(t5_app("provider-key-state"));
    write_provider_fixture(&app.app_data);
    app.providers = Some(provider_keys_fixture());
    app.open_providers();
    let _ = drain(&rx);
    (app, rx)
}

fn not_connected(provider: &str) -> AppEvent {
    AppEvent::ProviderConnected(Ok(ConnectResult {
        connected: false,
        running: false,
        provider: provider.into(),
        model: None,
        kind: None,
        local: false,
        models: Vec::new(),
    }))
}

fn connect_requests(rx: &std::sync::mpsc::Receiver<WorkerCommand>) -> usize {
    drain(rx)
        .iter()
        .filter(|command| matches!(command, WorkerCommand::ConnectProviderKey { .. }))
        .count()
}

#[test]
fn a_reply_that_is_not_connected_is_shown_in_the_overlay() {
    let (mut app, rx) = provider_key_app();
    press(&mut app, KeyCode::Char('n'));
    type_text(&mut app, "key-the-daemon-cannot-use");
    press(&mut app, KeyCode::Enter);
    assert_eq!(connect_requests(&rx), 1);
    app.update(not_connected("openrouter"));
    assert!(
        matches!(
            &app.overlay,
            Overlay::ProviderKey { error: Some(error), .. }
                if error.contains("did not report a connection")
        ),
        "{:?}",
        app.overlay
    );
    let frame = text(&ui::render(&app, 120, 40));
    assert!(!frame.contains("connecting and testing"), "{frame}");
    assert!(frame.contains("did not report a connection"), "{frame}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(connect_requests(&rx), 1, "the key can be tried again");
}

#[test]
fn enter_while_a_key_is_being_tested_sends_one_request() {
    let (mut app, rx) = provider_key_app();
    press(&mut app, KeyCode::Char('n'));
    type_text(&mut app, "a-real-looking-key");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        connect_requests(&rx),
        1,
        "every request is a real test call to the provider"
    );
}
