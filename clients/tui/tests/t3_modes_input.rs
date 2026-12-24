mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::api;
use hutch_tui::app::{Focus, Overlay, Screen};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::{BotModel, BotView};
use hutch_tui::ui;
use support::t3::*;

#[test]
fn runs_screen_selects_a_run_and_opens_t2_run_detail_and_receipts() {
    let mut app = keyboard_app();
    let today = api::today_utc();
    let (second_run, second_detail) = chat_run(
        "run-second",
        "default",
        "second main run",
        "completed",
        true,
        &format!("{today}T09:20:00.000Z"),
    );
    app.runs.insert(1, second_run);
    app.work.details.insert("run-second".into(), second_detail);
    let (mut app, _rx) = wired(app);
    app.screen = Screen::Chat;
    press_mod(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    type_text(&mut app, "runs in this chat");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Runs);
    assert_eq!(app.work.runs_selected, 0);
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.work.runs_selected, 1);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::RunDetail);
    assert_eq!(app.work.run_detail_run.as_deref(), Some("run-second"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Runs);
    app.work.runs_selected = 0;
    press(&mut app, KeyCode::Char('r'));
    assert_eq!(app.screen, Screen::RunDetail);
    assert_eq!(app.work.run_detail_run.as_deref(), Some("run-main"));
    assert_eq!(app.work.run_focus, hutch_tui::work::RunPane::Receipts);
    assert_eq!(app.focus, Focus::Receipts);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Runs);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Chat);
}

fn model_update(commands: Vec<WorkerCommand>) -> (String, String, String, String) {
    commands
        .into_iter()
        .find_map(|command| match command {
            WorkerCommand::UpdateBotModel {
                bot_id,
                provider,
                model,
                key,
                ..
            } => Some((bot_id, provider, model, key)),
            _ => None,
        })
        .expect("model update command")
}

#[test]
fn model_selection_writes_through_the_channel_for_a_configured_bot() {
    let app = keyboard_app();
    let (mut app, rx) = wired(app);
    press_mod(&mut app, KeyCode::Char('m'), KeyModifiers::CONTROL);
    assert_eq!(app.screen, Screen::Models);
    let view = app.work.models.as_ref().expect("models");
    let start = app.work.models_selected;
    assert_eq!(
        view.selected(start).map(|choice| choice.id.as_str()),
        Some("deepseek-v4-flash")
    );
    press(&mut app, KeyCode::Char('k'));
    let selected = app
        .work
        .models
        .as_ref()
        .and_then(|view| view.selected(app.work.models_selected))
        .expect("next model")
        .clone();
    press(&mut app, KeyCode::Enter);
    let update = model_update(drain(&rx));
    assert_eq!(update.0, "default");
    assert_eq!(update.1, selected.provider);
    assert_eq!(update.2, selected.id);
    assert!(update.3.len() >= 8);
    assert!(app.notice.as_deref().unwrap_or("").contains("selecting"));
    let updated = BotView {
        id: "default".into(),
        configured: true,
        name: "Hutch".into(),
        face: "hutch".into(),
        model: Some(BotModel {
            provider: Some(selected.provider.clone()),
            model: Some(selected.id.clone()),
            zdr: false,
            persistent: false,
        }),
        ..Default::default()
    };
    app.update(AppEvent::BotModelUpdated(Ok(updated)));
    assert!(
        app.main_bot
            .as_ref()
            .and_then(|bot| bot.model.as_ref())
            .and_then(|model| model.model.as_deref())
            == Some(selected.id.as_str())
    );
}

#[test]
fn model_selection_blocks_honestly_for_the_implicit_main_bot() {
    let mut blocked = keyboard_app();
    blocked.main_bot = Some(BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        face: "hutch".into(),
        ..Default::default()
    });
    blocked.bots = vec![blocked.main_bot.clone().expect("main")];
    let (mut blocked, blocked_rx) = wired(blocked);
    press_mod(&mut blocked, KeyCode::Char('m'), KeyModifiers::CONTROL);
    press(&mut blocked, KeyCode::Enter);
    assert!(blocked_rx.try_recv().is_err());
    assert!(
        blocked
            .notice
            .as_deref()
            .unwrap_or("")
            .starts_with("blocked:")
    );
}

#[test]
fn history_and_search_type_navigate_open_targets_and_clear_on_esc() {
    let app = keyboard_app();
    let (mut app, _rx) = wired(app);
    press_mod(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Char('5'));
    assert_eq!(app.screen, Screen::History);
    type_text(&mut app, "scout");
    assert_eq!(app.history_chats().len(), 1);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Chat);
    assert_eq!(app.active_chat_id, "job-receipts");

    app.screen = Screen::Chat;
    app.overlay = Overlay::None;
    press_mod(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Char('5'));
    type_text(&mut app, "zzzz");
    assert_eq!(app.history_chats().len(), 0);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::History);
    assert!(app.work.history_filter.is_empty());
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Chat);

    app.screen = Screen::Chat;
    press_mod(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Char('6'));
    assert_eq!(app.screen, Screen::Search);
    type_text(&mut app, "receipts");
    assert_eq!(app.work.search_result.total, 5);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Chat);
    assert_eq!(app.active_chat_id, "job-receipts");

    app.screen = Screen::Chat;
    app.overlay = Overlay::None;
    app.open_search();
    type_text(&mut app, "receipts");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::RunDetail);
    assert_eq!(app.work.run_detail_run.as_deref(), Some("run-job"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Search);
    app.work.search_selected = 3;
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::Memory { .. }));
    let overlay = support::text(&ui::render(&app, 120, 40));
    assert!(overlay.contains("Keeps receipts by vendor."), "{overlay}");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Search);
    assert!(app.work.search_query.is_empty());
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Chat);
}
