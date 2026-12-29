//! Settings · Computer use in the terminal (Figma screen 63, part of 65):
//! this computer's checks, one agent's browser access and the browsers open
//! now. `k` checks again, `a` moves to the next agent, space turns its
//! browser on or off, `s` stops the browser open now.
mod support;

use crossterm::event::KeyCode;
use hutch_tui::events::{AppEvent, WorkerCommand};
use serde_json::json;
use support::t3::{bot_view, press, type_text, wired};
use support::t5::*;

fn diagnostics() -> serde_json::Value {
    json!({"rows": [
        {"id": "this_computer", "title": "This computer", "state": "ok", "detail": "linux · X11 session."},
        {"id": "desktop", "title": "Desktop control", "state": "unavailable", "detail": "Not in this version."},
        {"id": "browser_helper", "title": "Browser helper", "state": "ok", "detail": "agent-browser 0.45.1 matches Hutch's pinned build."},
        {"id": "chrome", "title": "Chrome for Testing", "state": "needs", "detail": "Check again to verify it."}
    ]})
}

fn access(on: bool) -> serde_json::Value {
    json!({"agent_id": "alpha", "browser": on, "desktop": false, "level": 0,
        "profile": {"exists": true, "bytes": 2048, "open": false},
        "allowed_sites": [{"value": "shop.example.com", "include_subdomains": true, "auto_allow": true}],
        "policy_unavailable": null, "outside_list": "refused"})
}

fn opened() -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let mut app = t5_app("computer");
    app.bots = vec![
        routine_bot(),
        bot_view("beta", "Research", "ghost bell", true),
    ];
    let (mut app, rx) = wired(app);
    app.open_computer();
    (app, rx)
}

fn loaded(
    on: bool,
) -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let (mut app, rx) = opened();
    while rx.try_recv().is_ok() {}
    app.update(AppEvent::ComputerDiagnostics(Ok(diagnostics())));
    app.update(AppEvent::ComputerSessions(Ok(json!([{"bot_id": "alpha", "run_id": "run-1", "busy": false, "idle_seconds": 12, "url": "https://shop.example.com/"}]))));
    app.update(AppEvent::ComputerAccess(Ok(access(on))));
    (app, rx)
}

#[test]
fn opening_computer_use_reads_the_checks_sessions_and_the_first_agents_access() {
    let (_app, rx) = opened();
    match rx.try_recv().expect("command") {
        WorkerCommand::RefreshComputer { agent } => assert_eq!(agent.as_deref(), Some("alpha")),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn the_screen_shows_checks_access_and_open_browsers_in_words() {
    let (app, _rx) = loaded(true);
    let screen = assert_frame_size(&app, 120, 40);
    for want in [
        "Settings · Computer use",
        "6 Computer use",
        "Browser helper",
        "ready",
        "needs you",
        "not in this version",
        "AGENT ACCESS · MAIL",
        "[x] on",
        "level 0 · hutch browser · its own profile",
        "[ ] off",
        "shop.example.com and subdomains · others are refused",
        "pay, sign, delete · secret fields",
        "BROWSERS OPEN NOW",
        "Mail · https://shop.example.com/",
    ] {
        assert!(screen.contains(want), "missing {want:?}\n{screen}");
    }
}

#[test]
fn keys_check_again_switch_agent_toggle_and_stop() {
    let (mut app, rx) = loaded(true);
    press(&mut app, KeyCode::Char('k'));
    assert!(matches!(
        rx.try_recv(),
        Ok(WorkerCommand::ComputerCheckAgain)
    ));
    press(&mut app, KeyCode::Char(' '));
    match rx.try_recv().expect("toggle") {
        WorkerCommand::SetBrowser { bot_id, on, key } => {
            assert_eq!((bot_id.as_str(), on), ("alpha", false));
            assert!(key.starts_with("hutch-tui-computer-alpha-"), "{key}");
        }
        other => panic!("unexpected {other:?}"),
    }
    press(&mut app, KeyCode::Char('s'));
    match rx.try_recv().expect("stop") {
        WorkerCommand::StopBrowser { bot_id } => assert_eq!(bot_id, "alpha"),
        other => panic!("unexpected {other:?}"),
    }
    press(&mut app, KeyCode::Char('a'));
    match rx.try_recv().expect("next agent") {
        WorkerCommand::RefreshComputer { agent } => assert_eq!(agent.as_deref(), Some("beta")),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn space_waits_for_the_access_to_load_and_says_why() {
    let (mut app, rx) = opened();
    while rx.try_recv().is_ok() {}
    press(&mut app, KeyCode::Char(' '));
    assert!(
        rx.try_recv().is_err(),
        "nothing is sent before the access is read"
    );
    let screen = assert_frame_size(&app, 120, 40);
    assert!(screen.contains("reading"), "{screen}");
}

#[test]
fn a_policy_that_cannot_be_read_is_said_plainly() {
    let (mut app, _rx) = loaded(true);
    let mut broken = access(true);
    broken["policy_unavailable"] = json!("workspace is missing");
    app.update(AppEvent::ComputerAccess(Ok(broken)));
    let screen = assert_frame_size(&app, 120, 40);
    assert!(
        screen.contains("policy can't be read · every site is refused"),
        "{screen}"
    );
}

#[test]
fn n_opens_add_site_and_enter_sends_it_for_the_shown_agent() {
    let (mut app, rx) = loaded(true);
    press(&mut app, KeyCode::Char('n'));
    let screen = assert_frame_size(&app, 120, 40);
    assert!(screen.contains("Add a site for"), "{screen}");
    assert!(screen.contains("also allow its subdomains"), "{screen}");
    type_text(&mut app, "docs.python.org");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    match rx.try_recv().expect("add site") {
        WorkerCommand::AddComputerSite {
            bot_id,
            value,
            include_subdomains,
            key,
        } => {
            assert_eq!(bot_id, "alpha");
            assert_eq!(value, "docs.python.org");
            assert!(include_subdomains);
            assert!(key.starts_with("hutch-tui-computer-site-alpha-"), "{key}");
        }
        other => panic!("unexpected {other:?}"),
    }
    let problem = hutch_tui::model::Problem::new(422, "invalid_domain", "not a host");
    app.update(AppEvent::ComputerChanged {
        verb: "add docs.python.org".to_string(),
        result: Err(problem),
    });
    let screen = assert_frame_size(&app, 120, 40);
    assert!(screen.contains("not a host"), "{screen}");
    app.update(AppEvent::ComputerChanged {
        verb: "add docs.python.org".to_string(),
        result: Ok(json!({"agent_id": "alpha"})),
    });
    let screen = assert_frame_size(&app, 120, 40);
    assert!(!screen.contains("Add a site for"), "{screen}");
}

#[test]
fn agents_arriving_after_the_screen_opened_read_the_first_agents_access() {
    let mut app = t5_app("computer-late");
    app.bots = Vec::new();
    let (mut app, rx) = wired(app);
    app.open_computer();
    match rx.try_recv().expect("first read") {
        WorkerCommand::RefreshComputer { agent } => assert_eq!(agent, None),
        other => panic!("unexpected {other:?}"),
    }
    app.update(AppEvent::Bots(Ok(vec![routine_bot()])));
    match rx.try_recv().expect("access read") {
        WorkerCommand::RefreshComputer { agent } => assert_eq!(agent.as_deref(), Some("alpha")),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_check_still_running_is_read_again_after_three_seconds() {
    let (mut app, rx) = opened();
    while rx.try_recv().is_ok() {}
    app.tick_motion(1_000);
    let mut checking = diagnostics();
    checking["rows"][3]["state"] = json!("checking");
    app.update(AppEvent::ComputerDiagnostics(Ok(checking)));
    assert_eq!(app.next_redraw_deadline_ms(), Some(4_000));
    app.tick_motion(2_000);
    assert!(rx.try_recv().is_err(), "too early");
    app.tick_motion(4_000);
    match rx.try_recv().expect("re-read") {
        WorkerCommand::RefreshComputer { agent } => assert_eq!(agent, None),
        other => panic!("unexpected {other:?}"),
    }
    app.update(AppEvent::ComputerDiagnostics(Ok(diagnostics())));
    assert_eq!(
        app.next_redraw_deadline_ms(),
        None,
        "nothing is checking now"
    );
}
