//! Live session in the terminal (Figma screen 65): the first browser's state,
//! its run's browser steps and the take over / hand back / pause keys.
mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::Screen;
use hutch_tui::events::{AppEvent, WorkerCommand};
use serde_json::json;
use support::t3::{bot_view, press, wired};
use support::t5::*;

fn sessions(state: &str) -> serde_json::Value {
    json!([{"bot_id": "alpha", "run_id": "run-214", "busy": false, "state": state, "url": "https://shop.example.com/"}])
}

fn rows() -> serde_json::Value {
    json!({"run_id": "run-214", "private": false, "pictures": false, "rows": [
        {"kind": "step", "at": "2026-12-29T14:01:12Z", "tool": "computer_open", "class": "network", "sentence": "opened shop.example.com", "outcome": "done"},
        {"kind": "session", "at": "2026-12-29T14:01:10Z", "sentence": "You took over the browser"}
    ]})
}

fn opened(
    state: &str,
) -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let mut app = t5_app("computer-live");
    app.bots = vec![bot_view("alpha", "Research", "ghost bell", true)];
    let (mut app, rx) = wired(app);
    app.open_computer_live();
    while rx.try_recv().is_ok() {}
    app.update(AppEvent::ComputerSessions(Ok(sessions(state))));
    (app, rx)
}

#[test]
fn opening_the_live_screen_reads_sessions_then_the_first_run_screen() {
    let (mut app, rx) = opened("agent_controlled");
    match rx.try_recv().expect("screen fetch") {
        WorkerCommand::FetchComputerScreen(run_id) => assert_eq!(run_id, "run-214"),
        other => panic!("unexpected {other:?}"),
    }
    app.update(AppEvent::ComputerScreen(Ok(rows())));
    let screen = assert_frame_size(&app, 120, 40);
    for want in [
        "Live session",
        "Research’s browser",
        "working · https://shop.example.com/",
        "SCREEN · RUN …214",
        "opened shop.example.com",
        "network · done",
        "You took over the browser",
        "COMPUTER SESSIONS",
        "s stop",
        "t take over",
        "h hand back",
        "no image is drawn in the terminal",
    ] {
        assert!(screen.contains(want), "missing {want:?}\n{screen}");
    }
}

#[test]
fn keys_take_over_hand_back_pause_resume_stop_and_go_back() {
    let (mut app, rx) = opened("agent_controlled");
    while rx.try_recv().is_ok() {}
    press(&mut app, KeyCode::Char('t'));
    match rx.try_recv().expect("takeover") {
        WorkerCommand::TakeoverBrowser(bot_id) => assert_eq!(bot_id, "alpha"),
        other => panic!("unexpected {other:?}"),
    }
    app.update(AppEvent::ComputerSessions(Ok(sessions("take_over"))));
    while rx.try_recv().is_ok() {}
    press(&mut app, KeyCode::Char('h'));
    match rx.try_recv().expect("hand back") {
        WorkerCommand::HandbackBrowser(bot_id) => assert_eq!(bot_id, "alpha"),
        other => panic!("unexpected {other:?}"),
    }
    app.update(AppEvent::ComputerSessions(Ok(sessions("paused"))));
    while rx.try_recv().is_ok() {}
    press(&mut app, KeyCode::Char(' '));
    match rx.try_recv().expect("resume") {
        WorkerCommand::ResumeBrowser(bot_id) => assert_eq!(bot_id, "alpha"),
        other => panic!("unexpected {other:?}"),
    }
    app.update(AppEvent::ComputerSessions(Ok(sessions("agent_controlled"))));
    while rx.try_recv().is_ok() {}
    press(&mut app, KeyCode::Char(' '));
    match rx.try_recv().expect("pause") {
        WorkerCommand::PauseBrowser(bot_id) => assert_eq!(bot_id, "alpha"),
        other => panic!("unexpected {other:?}"),
    }
    press(&mut app, KeyCode::Char('s'));
    match rx.try_recv().expect("stop") {
        WorkerCommand::StopBrowser { bot_id } => assert_eq!(bot_id, "alpha"),
        other => panic!("unexpected {other:?}"),
    }
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Computer);
}

#[test]
fn an_empty_session_list_says_no_browser_is_open() {
    let app = t5_app("computer-live-empty");
    let (mut app, _rx) = wired(app);
    app.open_computer_live();
    app.update(AppEvent::ComputerSessions(Ok(json!([]))));
    let screen = assert_frame_size(&app, 120, 40);
    assert!(screen.contains("no browser is open"), "{screen}");
    assert!(
        screen.contains("nothing to stop, pause or hand back"),
        "{screen}"
    );
}
