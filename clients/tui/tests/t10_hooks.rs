//! Webhook tokens from the Routines screen: each webhook trigger row says
//! whether it has a token of its own, `w` makes or replaces one and shows it
//! once, and `x` removes it. Replacing and removing ask for a second press.
mod support;

use crossterm::event::KeyCode;
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::Problem;
use hutch_tui::work::Overlay;
use hutch_tui::work::parse_rfc3339_secs;
use hutch_tui::work::routines::HookView;
use serde_json::json;
use support::t3::{press, wired};
use support::t5::*;

const TOKEN: &str = "hk_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn hook(token_set: bool) -> HookView {
    serde_json::from_value(json!({
        "bot_id": "alpha", "path": "/hooks/job", "inbound_path": "/hooks/hooks/job",
        "token_set": token_set
    }))
    .expect("hook")
}

fn opened(
    token_set: bool,
) -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let mut app = t5_app("hooks");
    app.bots.push(routine_bot());
    app.update(AppEvent::Hooks(Ok(vec![hook(token_set)])));
    let (mut app, rx) = wired(app);
    app.open_routines_at(parse_rfc3339_secs("2026-12-16T13:00:00Z").expect("clock"));
    while rx.try_recv().is_ok() {}
    let index = app
        .work
        .routines
        .iter()
        .position(|row| row.hook_path.is_some())
        .expect("webhook row");
    app.work.routines_selected = index;
    (app, rx)
}

fn text(app: &hutch_tui::app::App) -> String {
    assert_frame_size(app, 120, 40)
}

#[test]
fn a_webhook_row_says_whether_it_has_a_token_of_its_own() {
    let (app, _rx) = opened(false);
    let screen = text(&app);
    assert!(
        screen.contains("token: none · callers use the old bearer route · w makes one"),
        "{screen}"
    );
    let (app, _rx) = opened(true);
    let screen = text(&app);
    assert!(
        screen.contains("token: set · send it in X-Hutch-Hook-Token to POST /hooks/hooks/job"),
        "{screen}"
    );
}

#[test]
fn w_makes_a_token_and_shows_it_once() {
    let (mut app, rx) = opened(false);
    press(&mut app, KeyCode::Char('w'));
    match rx.try_recv().expect("command") {
        WorkerCommand::IssueHookToken { bot_id, path, key } => {
            assert_eq!((bot_id.as_str(), path.as_str()), ("alpha", "/hooks/job"));
            assert!(key.starts_with("hutch-tui-hook-token-alpha-"));
        }
        other => panic!("unexpected {other:?}"),
    }
    app.update(AppEvent::HookTokenIssued(Ok(json!({
        "bot_id": "alpha", "path": "/hooks/job", "inbound_path": "/hooks/hooks/job",
        "header": "X-Hutch-Hook-Token", "token": TOKEN
    }))));
    let screen = text(&app);
    assert!(screen.contains("X-Hutch-Hook-Token: hk_0123"), "{screen}");
    assert!(screen.contains("not shown again"), "{screen}");
    assert!(!app.notice.as_deref().unwrap_or("").contains("hk_"));
    press(&mut app, KeyCode::Esc);
    assert!(matches!(app.overlay, Overlay::None));
    assert!(
        !text(&app).contains(TOKEN),
        "closing the overlay drops the token"
    );
}

#[test]
fn replacing_and_removing_a_token_each_need_a_second_press() {
    let (mut app, rx) = opened(true);
    press(&mut app, KeyCode::Char('w'));
    assert!(rx.try_recv().is_err(), "first press only asks");
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("press w again")),
        "{:?}",
        app.notice
    );
    press(&mut app, KeyCode::Char('w'));
    assert!(matches!(
        rx.try_recv(),
        Ok(WorkerCommand::IssueHookToken { .. })
    ));
    press(&mut app, KeyCode::Char('x'));
    assert!(rx.try_recv().is_err());
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("press x again")),
        "{:?}",
        app.notice
    );
    let webhook_row = app.work.routines_selected;
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.work.routines_selected, webhook_row);
    press(&mut app, KeyCode::Char('x'));
    assert!(
        rx.try_recv().is_err(),
        "moving away cancels the pending removal"
    );
    press(&mut app, KeyCode::Char('x'));
    match rx.try_recv().expect("command") {
        WorkerCommand::RevokeHookToken { bot_id, path } => {
            assert_eq!((bot_id.as_str(), path.as_str()), ("alpha", "/hooks/job"));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_replayed_issue_says_the_token_is_not_shown_again_and_errors_are_shown() {
    let (mut app, _rx) = opened(false);
    app.update(AppEvent::HookTokenIssued(Ok(
        json!({"replayed": true, "token": null}),
    )));
    assert!(matches!(app.overlay, Overlay::None));
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("not shown again")),
        "{:?}",
        app.notice
    );
    app.update(AppEvent::HookTokenRevoked(Err(Problem::new(
        404,
        "unknown_trigger",
        "no such trigger",
    ))));
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("could not remove")),
        "{:?}",
        app.notice
    );
}

#[test]
fn w_on_a_row_that_is_not_a_webhook_sends_nothing() {
    let (mut app, rx) = opened(false);
    app.work.routines_selected = 0;
    press(&mut app, KeyCode::Char('w'));
    press(&mut app, KeyCode::Char('x'));
    assert!(rx.try_recv().is_err());
}
