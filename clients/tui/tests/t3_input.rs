mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::app::{App, Overlay, Screen};
use hutch_tui::ui;
use hutch_tui::work::chats::PRIVATE_LABEL;
use support::t3::*;
use support::*;

fn app_with_private() -> App {
    let mut app = keyboard_app();
    let secret = "Private salary negotiation";
    let mut private = main_run(
        "run-private",
        "default",
        secret,
        "completed",
        true,
        Some(0.001),
    );
    private.session_id = Some("sess-private".into());
    let private_detail = made_detail(
        private.clone(),
        vec![
            run_started_event(1, 1, secret, "default", true),
            run_ended_event(2, 2, "top secret reply"),
        ],
        vec![],
    );
    app.runs.push(private);
    app.work
        .details
        .insert("run-private".into(), private_detail);
    app
}

fn app_with_waiting_bot() -> App {
    let mut app = keyboard_app();
    app.bots
        .push(bot_view("waiting-bot", "Waiting", "hopper hare", true));
    let waiting_run = main_run(
        "run-waiting",
        "waiting-bot",
        "waiting work",
        "waiting_approval",
        false,
        Some(0.02),
    );
    let waiting_detail = made_detail(
        waiting_run.clone(),
        vec![
            run_started_event(1, 1, "waiting work", "waiting-bot", false),
            run_ended_event(2, 2, "waiting"),
        ],
        vec![],
    );
    app.runs.insert(0, waiting_run);
    app.work
        .details
        .insert("run-waiting".into(), waiting_detail);
    let pending = approval(
        "a-wait",
        "run-waiting",
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-wait",
    );
    app.work.approvals = vec![pending];
    app
}

#[test]
fn switcher_opens_filters_switches_and_redacts_private_chats() {
    let app = app_with_private();
    let secret = "Private salary negotiation";
    let (mut app, _rx) = wired(app);

    press_mod(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    assert!(matches!(app.overlay, Overlay::Switcher { .. }));
    assert_eq!(app.switcher_entries("").len(), 3);
    type_text(&mut app, "receipts");
    let filtered = app.switcher_entries("receipts");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].chat.id, "job-receipts");
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    assert!(matches!(
        &app.overlay,
        Overlay::Switcher { filter, .. } if filter == "receip"
    ));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Chat);
    assert_eq!(app.active_chat_id, "job-receipts");
    assert_eq!(
        app.current_run.as_ref().map(|run| run.id.as_str()),
        Some("run-job")
    );
    assert_eq!(app.overlay, Overlay::None);
    let text = support::text(&ui::render(&app, 120, 40));
    assert!(text.contains("Job chat · receipts cleanup"), "{text}");

    press_mod(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    type_text(&mut app, "private");
    assert_eq!(app.switcher_entries("private").len(), 1);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(app.active_chat_id, "job-receipts");
    assert_eq!(app.notice.as_deref(), Some(PRIVATE_LABEL));
    let frame = support::text(&ui::render(&app, 120, 40));
    assert!(!frame.contains(secret), "{frame}");
    assert!(!frame.contains("run-private"), "{frame}");
    assert!(!frame.contains("top secret reply"), "{frame}");
}

#[test]
fn palette_commands_reach_t3_screens_and_new_chat() {
    let app = keyboard_app();
    let (mut app, rx) = wired(app);
    for (filter, expected) in [
        ("assistants", Screen::Assistants),
        ("all bots", Screen::AllBots),
        ("runs in this chat", Screen::Runs),
        ("chat history", Screen::History),
        ("search", Screen::Search),
        ("model selection", Screen::Models),
        ("activity and standing rules", Screen::Activity),
    ] {
        app.screen = Screen::Chat;
        app.overlay = Overlay::None;
        press_mod(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
        type_text(&mut app, filter);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.screen, expected, "palette filter {filter}");
        assert_eq!(app.overlay, Overlay::None, "palette filter {filter}");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.screen, Screen::Chat, "esc returns from {expected:?}");
        drain(&rx);
    }
    app.screen = Screen::Chat;
    press_mod(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    type_text(&mut app, "new chat");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::NewChat { .. }));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
}

#[test]
fn goto_and_global_keys_cover_the_colony_screens() {
    let app = keyboard_app();
    let (mut app, rx) = wired(app);
    for (digit, expected) in [
        ('3', Screen::Assistants),
        ('4', Screen::AllBots),
        ('5', Screen::History),
        ('6', Screen::Search),
        ('2', Screen::Activity),
    ] {
        app.screen = Screen::Chat;
        press_mod(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Char(digit));
        assert_eq!(app.screen, expected, "go to {digit}");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.screen, Screen::Chat);
        drain(&rx);
    }
    app.screen = Screen::Chat;
    press_mod(&mut app, KeyCode::Char('m'), KeyModifiers::CONTROL);
    assert_eq!(app.screen, Screen::Models);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Chat);
    app.sidebar_visible = true;
    press_mod(&mut app, KeyCode::Char('b'), KeyModifiers::CONTROL);
    assert!(!app.sidebar_visible);
    press_mod(&mut app, KeyCode::Char('b'), KeyModifiers::CONTROL);
    assert!(app.sidebar_visible);
    drain(&rx);
}

#[test]
fn new_chat_and_actions_work_from_the_keyboard() {
    let app = keyboard_app();
    let (mut app, _rx) = wired(app);
    press_mod(&mut app, KeyCode::Char('n'), KeyModifiers::CONTROL);
    assert!(matches!(app.overlay, Overlay::NewChat { selected: 0 }));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(app.screen, Screen::Chat);
    assert_eq!(app.active_bot_id, "research");
    assert!(app.current_run.is_none());
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("new chat with Scout")
    );
    press(&mut app, KeyCode::Char('/'));
    assert!(matches!(app.overlay, Overlay::Actions { selected: 0 }));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
    app.composer = "draft".into();
    press(&mut app, KeyCode::Char('/'));
    assert!(app.composer.ends_with('/'));
    app.composer.clear();
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Search);
    press(&mut app, KeyCode::Char('?'));
    assert!(matches!(app.overlay, Overlay::Help));
    press_mod(&mut app, KeyCode::Char('/'), KeyModifiers::CONTROL);
    assert_eq!(app.overlay, Overlay::None);
    press(&mut app, KeyCode::Char('?'));
    press(&mut app, KeyCode::Char('q'));
    assert!(app.quit_requested);
}

#[test]
fn roster_reviews_approvals_and_opens_a_chat_by_keyboard() {
    let app = app_with_waiting_bot();
    let (mut app, _rx) = wired(app);
    press_mod(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(app.screen, Screen::Assistants);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('k'));
    app.work.roster_selected = 3;
    press(&mut app, KeyCode::Char('a'));
    assert!(matches!(app.overlay, Overlay::Record { .. }));
    press(&mut app, KeyCode::Esc);
    app.work.roster_selected = 2;
    press(&mut app, KeyCode::Char('a'));
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("no pending approval")
    );
    app.work.roster_selected = 1;
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Chat);
    assert_eq!(app.active_bot_id, "research");
    assert!(app.current_run.is_none());
}

#[test]
fn all_bots_reviews_approvals_and_opens_run_detail_by_keyboard() {
    let app = app_with_waiting_bot();
    let (mut app, _rx) = wired(app);
    press_mod(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Char('4'));
    assert_eq!(app.screen, Screen::AllBots);
    assert_eq!(app.work.allbots_selected, 0);
    assert_eq!(
        app.selected_all_bots_run().map(|run| run.id),
        Some("run-waiting".into())
    );
    press(&mut app, KeyCode::Char('a'));
    assert!(matches!(app.overlay, Overlay::Record { .. }));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::RunDetail);
    assert_eq!(app.work.run_detail_run.as_deref(), Some("run-waiting"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::AllBots);
}
