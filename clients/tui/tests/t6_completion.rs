mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::app::{Overlay, Screen};
use hutch_tui::events::WorkerCommand;
use hutch_tui::model::{Caps, CapsView, DaemonStatus, SpendSummary};
use hutch_tui::work::{ActivityPane, BotFieldKind};
use support::t3::{bot_view, drain, keyboard_app, press, press_mod, type_text, wired};

fn send_prompt_text(cmd: &WorkerCommand) -> Option<(&str, &str)> {
    match cmd {
        WorkerCommand::SendPrompt { bot_id, prompt, .. } => {
            Some((bot_id.as_str(), prompt.as_str()))
        }
        _ => None,
    }
}

#[test]
fn posture_and_model_picker_shortcuts_work() {
    let (mut app, rx) = wired(keyboard_app());
    press_mod(
        &mut app,
        KeyCode::Char('A'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(matches!(
        app.overlay,
        Overlay::PostureSwitcher { selected: 0 }
    ));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.overlay, Overlay::None);
    assert!(app.notice.as_deref().unwrap_or("").contains("Activity"));

    press_mod(&mut app, KeyCode::Char('m'), KeyModifiers::CONTROL);
    assert_eq!(app.screen, Screen::Models);

    app.open_chat("main");
    press_mod(
        &mut app,
        KeyCode::Char('M'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(matches!(
        app.overlay,
        Overlay::ModelPicker {
            for_next_run: true,
            ..
        }
    ));
    type_text(&mut app, "haiku");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.overlay, Overlay::None);
    assert!(app.work.t6.pending_next_run_model.is_some());
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::UpdateBotModel { .. }))
    );
}

#[test]
fn composer_edits_history_recall_and_help_typing_guards() {
    let (mut app, rx) = wired(keyboard_app());
    app.open_chat("main");
    type_text(&mut app, "first prompt");
    press(&mut app, KeyCode::Enter);
    app.sending = false;
    app.current_run = None;
    type_text(&mut app, "second prompt");
    press(&mut app, KeyCode::Enter);
    app.sending = false;
    app.current_run = None;
    let _ = drain(&rx);

    press(&mut app, KeyCode::Up);
    assert_eq!(app.composer, "second prompt");
    press(&mut app, KeyCode::Up);
    assert_eq!(app.composer, "first prompt");
    press(&mut app, KeyCode::Down);
    assert_eq!(app.composer, "second prompt");
    press_mod(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert_eq!(app.composer, "second ");
    press_mod(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert!(app.composer.is_empty());

    press(&mut app, KeyCode::Char('?'));
    assert_eq!(app.composer, "?");
    app.open_private_chat();
    app.composer.clear();
    press(&mut app, KeyCode::Char('?'));
    assert_eq!(app.composer, "?");
    app.open_search();
    type_text(&mut app, "foo?");
    assert_eq!(app.work.search_query, "foo?");
}

#[test]
fn filters_ctrl_g_letters_and_settings_five_tabs() {
    let (mut app, _rx) = wired(keyboard_app());
    press_mod(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    type_text(&mut app, "jk");
    assert!(matches!(&app.overlay, Overlay::Switcher { filter, .. } if filter == "jk"));
    press(&mut app, KeyCode::Esc);

    app.open_history();
    type_text(&mut app, "ajkg");
    assert_eq!(app.work.history_filter, "ajkg");
    press(&mut app, KeyCode::Esc);
    assert!(app.work.history_filter.is_empty());

    for (key, expected) in [
        ('f', Screen::Feed),
        ('a', Screen::Activity),
        ('u', Screen::Assistants),
        ('b', Screen::AllBots),
        ('m', Screen::Models),
        ('l', Screen::Files),
        ('r', Screen::Routines),
        ('/', Screen::Search),
        ('h', Screen::History),
        ('s', Screen::Settings),
        ('p', Screen::Providers),
        ('t', Screen::Themes),
    ] {
        press_mod(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Char(key));
        assert_eq!(app.screen, expected, "ctrl+g {key} failed");
    }
    app.open_settings();
    for expected in [
        Screen::Models,
        Screen::Providers,
        Screen::Themes,
        Screen::Activity,
    ] {
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.screen, expected);
    }
    assert_eq!(app.work.activity_focus, ActivityPane::Rules);
    press(&mut app, KeyCode::Char('1'));
    assert_eq!(app.screen, Screen::Settings);
}

#[test]
fn mention_popup_routing_and_slash_commands() {
    let (mut app, rx) = wired(keyboard_app());
    app.open_chat("main");
    type_text(&mut app, "@Sco");
    assert!(app.active_mention().is_some());
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.composer, "@Scout ");
    type_text(&mut app, "audit receipts");
    press(&mut app, KeyCode::Enter);
    let cmds = drain(&rx);
    assert!(
        cmds.iter()
            .any(|c| send_prompt_text(c) == Some(("research", "audit receipts")))
    );

    press(&mut app, KeyCode::Char('@'));
    assert!(app.active_mention().is_some());
    press(&mut app, KeyCode::Esc);
    assert!(app.active_mention().is_none());
    app.composer.clear();

    press(&mut app, KeyCode::Char('/'));
    assert!(matches!(app.overlay, Overlay::Actions { .. }));
    press(&mut app, KeyCode::Char('m'));
    assert_eq!(app.composer, "/m");
    type_text(&mut app, "odel");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(
        app.overlay,
        Overlay::ModelPicker {
            for_next_run: false,
            ..
        }
    ));
    press(&mut app, KeyCode::Char('s'));
    assert_eq!(app.screen, Screen::Models);
    app.open_chat("main");
    type_text(&mut app, "/private");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::PrivateChat);
}

#[test]
fn bot_settings_editing_new_bot_and_implicit_bot_block() {
    let (mut app, rx) = wired(keyboard_app());
    app.open_assistants(None);
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('c'));
    assert_eq!(app.screen, Screen::BotSettings);
    assert_eq!(app.work.t6.bot_settings_id.as_deref(), Some("research"));

    press(&mut app, KeyCode::Char('f'));
    for _ in 0..5 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(
        drain(&rx)
            .iter()
            .filter(|c| matches!(c, WorkerCommand::PatchBot { .. }))
            .count(),
        2
    );

    press(&mut app, KeyCode::Char('G'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.work.t6.bot_settings_edit.as_ref().map(|e| e.field),
        Some(BotFieldKind::Name)
    );
    app.work.t6.bot_settings_edit.as_mut().expect("edit").value = "Scout-2".into();
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::PatchBot { .. }))
    );

    app.bots.push(bot_view("implicit", "Ghost", "hutch", false));
    app.open_bot_settings("implicit");
    press(&mut app, KeyCode::Char('f'));
    assert!(drain(&rx).is_empty());
    assert!(app.notice.as_deref().unwrap_or("").contains("blocked"));

    app.open_assistants(None);
    press(&mut app, KeyCode::Char('n'));
    type_text(&mut app, "Librarian");
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "Organize archive");
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::CreateBot { .. }))
    );
}

#[test]
fn edge_cases_offline_and_daily_cap_recovery() {
    let (mut app, rx) = wired(keyboard_app());
    app.set_viewport(120, 40);
    app.open_chat("main");
    app.channel_connected = false;
    app.status = Some(DaemonStatus {
        state: "stopped".into(),
        ..Default::default()
    });
    press(&mut app, KeyCode::Char('s'));
    press(&mut app, KeyCode::Char('r'));
    let cmds = drain(&rx);
    assert!(cmds.iter().any(|c| matches!(c, WorkerCommand::StartDaemon)));
    assert!(cmds.iter().any(|c| matches!(c, WorkerCommand::RefreshAll)));

    app.channel_connected = true;
    app.status.as_mut().expect("status").state = "running".into();
    app.spend = Some(SpendSummary {
        today_usd: Some(2.5),
        today_unknown: false,
        day_cap_usd: Some(2.0),
        cost_records: 3,
        unpriced_records: 0,
    });
    app.caps = Some(CapsView {
        available: true,
        unavailable_reason: None,
        caps: Caps {
            per_run_usd: Some(0.5),
            per_day_usd: Some(2.0),
            ..Default::default()
        },
    });
    press(&mut app, KeyCode::Char('e'));
    assert!(matches!(app.overlay, Overlay::Spend { form: Some(_), .. }));
}

#[test]
fn utf8_mention_themes_filter_reset_and_new_bot_backtab_regressions() {
    let (mut app, _rx) = wired(keyboard_app());
    app.open_chat("main");
    app.handle_input(hutch_tui::events::InputEvent::Paste(
        "hi\u{00A0}@Sco".into(),
    ));
    let state = app.active_mention().expect("utf8 mention");
    assert_eq!(state.bots.len(), 1);
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.composer, "hi\u{00A0}@Scout ");

    app.open_themes();
    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "nord");
    assert!(app.work.t6.themes_filtering);
    press(&mut app, KeyCode::Enter);
    assert!(!app.work.t6.themes_filtering);
    assert!(app.work.t6.themes_filter.is_empty());
    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "drac");
    app.open_themes();
    assert!(!app.work.t6.themes_filtering);
    assert!(app.work.t6.themes_filter.is_empty());

    app.open_new_bot_overlay();
    press(&mut app, KeyCode::BackTab);
    assert!(matches!(app.overlay, Overlay::NewBot { field: 2, .. }));
}
