mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::app::Screen;
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::ui;
use serde_json::Value;
use std::fs;
use support::t3::*;
use support::t5::*;
use support::*;

fn read_json(path: &std::path::Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read json")).expect("json")
}

#[test]
fn settings_batching_writes_the_desktop_store_explicitly_and_confirms() {
    let mut app = t5_app("settings-batch");
    write_approvals_settings(&app.app_data, true);
    app.open_settings();
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.work.settings_selected, 1);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(app.work.settings_batch_pending, Some(false));
    let pending = text(&hutch_tui::ui::render(&app, 120, 40));
    assert!(pending.contains("pending off · saved on"), "{pending}");
    assert_eq!(
        read_json(&app.app_data.join("desktop/approvals-settings.json"))["batch_low_risk"]
            .as_bool(),
        Some(true),
        "toggle must not auto-save"
    );
    press(&mut app, KeyCode::Char('s'));
    assert_eq!(app.work.settings_batch_pending, None);
    assert!(!app.work.batch_setting);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("saved: approvals batching off")
    );
    let stored = read_json(&app.app_data.join("desktop/approvals-settings.json"));
    assert_eq!(stored["batch_low_risk"].as_bool(), Some(false));
    let mut reloaded = t5_app("settings-batch-reload");
    reloaded.set_app_data(app.app_data.clone());
    reloaded.open_settings();
    assert!(!reloaded.work.batch_setting);
    let screen = text(&hutch_tui::ui::render(&reloaded, 120, 40));
    assert!(
        screen.contains("low-risk approvals batched: off"),
        "{screen}"
    );
}

#[test]
fn settings_malformed_store_is_honest_and_is_not_overwritten() {
    let mut app = t5_app("settings-bad");
    write_text(
        &app.app_data.join("desktop/approvals-settings.json"),
        "not json\n",
    );
    app.open_settings();
    let screen = text(&hutch_tui::ui::render(&app, 120, 40));
    assert!(screen.contains("store error:"), "{screen}");
    assert!(app.work.batch_setting_error.is_some());
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Char('s'));
    assert!(app.notice.as_deref().unwrap_or("").contains("save failed:"));
    let raw = fs::read_to_string(app.app_data.join("desktop/approvals-settings.json"))
        .expect("still there");
    assert_eq!(raw, "not json\n");
}

#[test]
fn settings_caps_edit_sends_the_channel_caps_body_and_confirms() {
    let (mut app, rx) = wired(t5_app("settings-caps"));
    app.caps
        .as_mut()
        .expect("caps")
        .caps
        .per_action_class_usd
        .insert("read".into(), 0.2);
    app.open_settings();
    let initial = drain(&rx);
    assert!(
        initial
            .iter()
            .any(|command| matches!(command, WorkerCommand::RefreshSettings))
    );
    press(&mut app, KeyCode::Enter);
    assert!(app.work.settings_caps_edit.is_some());
    for _ in 0..3 {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "0.75");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Backspace);
    type_text(&mut app, "3");
    press(&mut app, KeyCode::Enter);
    let commands = drain(&rx);
    let body = commands
        .iter()
        .find_map(|command| match command {
            WorkerCommand::UpdateCaps { caps, .. } => Some(caps.clone()),
            _ => None,
        })
        .expect("UpdateCaps command");
    assert_eq!(body["per_run_usd"].as_f64(), Some(0.75));
    assert_eq!(body["per_day_usd"].as_f64(), Some(3.0));
    assert_eq!(body["per_action_class_usd"]["read"].as_f64(), Some(0.2));
    assert_eq!(app.notice.as_deref(), Some("saving policy caps"));
    let mut caps = app.caps.clone().expect("caps");
    caps.caps.per_run_usd = Some(0.75);
    caps.caps.per_day_usd = Some(3.0);
    app.update(AppEvent::CapsUpdated(Ok(caps)));
    assert_eq!(app.notice.as_deref(), Some("policy caps saved"));
    let screen = text(&hutch_tui::ui::render(&app, 120, 40));
    assert!(screen.contains("per-run $0.75"), "{screen}");
    assert!(screen.contains("per-day $3.00"), "{screen}");
}

#[test]
fn settings_honest_gaps_desktop_actions_and_tabs_work() {
    let mut app = t5_app("settings-gaps");
    app.open_settings();
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("notifications have no desktop or daemon store")
    );
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("sync is not in this build")
    );
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("data location:")
    );
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("desktop action: export")
    );
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("desktop action: delete")
    );
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(app.screen, Screen::Providers);
    press(&mut app, KeyCode::Char('4'));
    assert_eq!(app.screen, Screen::Themes);
    press(&mut app, KeyCode::Char('1'));
    assert_eq!(app.screen, Screen::Settings);
    press(&mut app, KeyCode::Char('2'));
    assert_eq!(app.screen, Screen::Models);
}

#[test]
fn theme_switch_via_cycle_palette_and_screen_announces_once_and_persists() {
    let mut app = t5_app("theme-input");
    app.screen = Screen::Chat;
    app.active_chat_id = "main".into();
    press_mod(
        &mut app,
        KeyCode::Char('t'),
        crossterm::event::KeyModifiers::CONTROL | crossterm::event::KeyModifiers::SHIFT,
    );
    assert_eq!(app.theme().name, "Hutch Light");
    assert_eq!(app.notice.as_deref(), Some("Theme: Hutch Light"));
    assert_eq!(app.screen, Screen::Chat);
    press_mod(
        &mut app,
        KeyCode::Char('t'),
        crossterm::event::KeyModifiers::CONTROL | crossterm::event::KeyModifiers::SHIFT,
    );
    assert_eq!(app.theme().name, "Dracula");
    assert_eq!(app.notice.as_deref(), Some("Theme: Dracula"));
    press_mod(
        &mut app,
        KeyCode::Char('k'),
        crossterm::event::KeyModifiers::CONTROL,
    );
    type_text(&mut app, "Theme: Nord");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.theme().name, "Nord");
    assert_eq!(app.notice.as_deref(), Some("Theme: Nord"));
    assert_eq!(app.screen, Screen::Chat);
    let saved = read_json(&app.app_data.join("desktop/tui-preferences.json"));
    assert_eq!(saved["theme"].as_str(), Some("Nord"));
    let mut reloaded = t5_app("theme-input-reload");
    reloaded.set_app_data(app.app_data.clone());
    assert_eq!(reloaded.theme().name, "Nord");
}

#[test]
fn themes_screen_navigation_switches_and_persists_all_eighteen() {
    let mut app = t5_app("themes-all");
    app.open_themes();
    for index in 0..18 {
        app.work.themes_selected = index;
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.theme_index, index);
        assert_eq!(
            app.notice.as_deref(),
            Some(format!("Theme: {}", app.themes[index].name).as_str())
        );
        assert!(app.theme().passes_contrast_bar());
        let saved = read_json(&app.app_data.join("desktop/tui-preferences.json"));
        assert_eq!(saved["theme"].as_str(), Some(app.themes[index].name));
    }
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.work.themes_selected, 17);
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.work.themes_selected, 16);
}

#[test]
fn palette_theme_filter_accepts_letters_k_and_j_after_query_starts() {
    let mut app = t3_app();
    app.screen = Screen::Chat;
    press_mod(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    type_text(&mut app, "Theme: Tokyo Night");
    let palette = text(&ui::render(&app, 120, 40));
    assert!(palette.contains("> Theme: Tokyo Night"), "{palette}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.theme().name, "Tokyo Night");
    assert_eq!(app.notice.as_deref(), Some("Theme: Tokyo Night"));
}
