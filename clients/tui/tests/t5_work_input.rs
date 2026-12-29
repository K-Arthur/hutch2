mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::{Overlay, Screen};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::work::models::load_models;
use std::fs;
use support::t3::*;
use support::t5::*;
use support::*;

fn assert_provider_key_actions(
    app: &mut hutch_tui::app::App,
    rx: &std::sync::mpsc::Receiver<WorkerCommand>,
) {
    press(app, KeyCode::Char('n'));
    assert!(matches!(app.overlay, Overlay::ProviderKey { .. }));
    press(app, KeyCode::Esc);
    for (key, needle) in [
        ('t', "checking the stored key for"),
        ('x', "removing the stored key for"),
        ('z', "desktop action: ZDR"),
    ] {
        press(app, KeyCode::Char(key));
        assert!(
            app.notice.as_deref().unwrap_or("").contains(needle),
            "key {key} notice {:?}",
            app.notice
        );
    }
    let key_commands = drain(rx);
    assert!(
        key_commands
            .iter()
            .any(|command| matches!(command, WorkerCommand::CheckProviderKey { .. }))
    );
    assert!(
        key_commands
            .iter()
            .any(|command| matches!(command, WorkerCommand::RemoveProviderKey { .. }))
    );
}

#[test]
fn providers_screen_agrees_with_models_loader_and_exposes_key_actions() {
    let (mut app, rx) = wired(t5_app("providers-input"));
    write_provider_fixture(&app.app_data);
    app.providers = Some(provider_keys_fixture());
    app.open_providers();
    let commands = drain(&rx);
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, WorkerCommand::RefreshProviders))
    );
    let view = app.work.providers_view.clone().expect("provider view");
    let models = load_models(&app.app_data, "default", None);
    assert_eq!(view.models.choices, models.choices);
    assert_eq!(view.models.rules, models.rules);
    assert_eq!(view.models.current_label(), models.current_label());
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.work.providers_selected, 1);
    press(&mut app, KeyCode::Enter);
    match &app.overlay {
        Overlay::Source { title, lines, .. } => {
            assert!(title.contains("OpenRouter"), "{title}");
            assert!(
                lines
                    .iter()
                    .any(|line| line.contains("keychain:hutch/openrouter/default"))
            );
            assert!(lines.iter().any(|line| line.contains("ZDR on")));
        }
        other => panic!("expected provider detail overlay, got {other:?}"),
    }
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
    assert_provider_key_actions(&mut app, &rx);
    press(&mut app, KeyCode::Char('r'));
    assert!(
        drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::RefreshProviders))
    );
    assert_eq!(app.screen, Screen::Providers);
}

fn routines_app() -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let (mut app, rx) = wired(t5_app("routines-input"));
    write_store_records(&app.app_data, &routine_records());
    write_watchers_config(&app.app_data);
    app.bots.push(routine_bot());
    app.update(AppEvent::Digest(Ok(digest_value())));
    app.open_routines();
    let commands = drain(&rx);
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, WorkerCommand::RefreshRoutines))
    );
    (app, rx)
}

#[test]
fn routines_screen_pauses_and_resumes_the_assistant() {
    let (mut app, rx) = routines_app();
    press(&mut app, KeyCode::Char('p'));
    let paused = drain(&rx);
    assert!(
        paused.iter().any(|command| matches!(
            command,
            WorkerCommand::PatchBot { patch, .. } if patch["paused"].as_bool() == Some(true)
        )),
        "{paused:?}"
    );
    assert!(
        app.notice.as_deref().unwrap_or("").contains("pausing Mail"),
        "{:?}",
        app.notice
    );
    let mut paused_bot = app
        .bots
        .iter()
        .find(|bot| bot.id == "alpha")
        .cloned()
        .expect("alpha");
    paused_bot.paused = true;
    paused_bot.paused_since = Some("2026-12-23T01:00:00Z".into());
    app.update(AppEvent::BotPatched(Ok(paused_bot)));
    let frame = text(&hutch_tui::ui::render(&app, 120, 40));
    assert!(frame.contains("paused · 2026-12-23T01:00:00Z"), "{frame}");
    press(&mut app, KeyCode::Char('p'));
    let resumed = drain(&rx);
    assert!(
        resumed.iter().any(|command| matches!(
            command,
            WorkerCommand::PatchBot { patch, .. } if patch["paused"].as_bool() == Some(false)
        )),
        "{resumed:?}"
    );
}

#[test]
fn routines_screen_opens_the_last_run_or_bot() {
    let (mut app, _rx) = routines_app();
    press(&mut app, KeyCode::Char('n'));
    assert!(
        matches!(app.overlay, Overlay::RoutineEdit(_)),
        "n opens the routine editor: {:?}",
        app.overlay
    );
    press(&mut app, KeyCode::Esc);
    assert!(matches!(app.overlay, Overlay::None));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::RunDetail);
    assert_eq!(app.work.run_detail_run.as_deref(), Some("run-busy"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Routines);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Start);
    app.open_routines();
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::RunDetail);
    assert_eq!(app.work.run_detail_run.as_deref(), Some("run-trig"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Routines);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Assistants);
    let expected = app
        .bots
        .iter()
        .position(|bot| bot.id == "alpha")
        .expect("alpha");
    assert_eq!(app.work.roster_selected, min(expected, app.bots.len() - 1));
}

#[test]
fn files_screen_opens_the_deliverable_read_only_and_export_stays_desktop() {
    let (mut app, _rx) = wired(t5_app("files-input"));
    write_drafts_fixture(&app.app_data);
    app.open_files();
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::Deliverable { index: 0, .. }));
    let overlay = text(&hutch_tui::ui::render(&app, 120, 40));
    for needle in [
        "Deliverable · Overnight review.md",
        "PROMPT",
        "Review the overnight inbox",
        "SOURCES",
        "write_file",
        "notes.txt",
        "seq 12",
        "CONTENT · READ-ONLY",
        "Scheduled report",
        "Checked the overnight inbox",
    ] {
        assert!(overlay.contains(needle), "missing {needle:?}\n{overlay}");
    }
    press(&mut app, KeyCode::PageDown);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
    let before: Vec<_> = fs::read_dir(&app.app_data)
        .expect("dir")
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    press(&mut app, KeyCode::Char('x'));
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("desktop action: export")
    );
    press(&mut app, KeyCode::Char('r'));
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("desktop action: reveal")
    );
    let after: Vec<_> = fs::read_dir(&app.app_data)
        .expect("dir")
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(before, after);
    assert!(!app.app_data.join("exports").exists());
}

#[test]
fn no_color_renderer_emits_no_rgb_escapes_and_force_repaints() {
    use hutch_tui::cell::render_diff_mode;
    use hutch_tui::theme::themes;
    let theme = themes().remove(2);
    let mut previous = hutch_tui::cell::CellBuffer::new(4, 2, hutch_tui::cell::Style::new());
    let next = previous.clone();
    let mut colored = Vec::new();
    render_diff_mode(&mut previous, &next, &mut colored, &theme, true, true).expect("render");
    let text = String::from_utf8(colored).expect("utf8");
    assert!(text.contains("38;2;"));
    assert!(text.contains("1;1H"));
    let mut plain = Vec::new();
    render_diff_mode(&mut previous, &next, &mut plain, &theme, false, true).expect("render");
    let text = String::from_utf8(plain).expect("utf8");
    assert!(!text.contains("38;2;"));
    assert!(!text.contains("48;2;"));
    assert!(text.contains("2;1H"));
}

fn min(a: usize, b: usize) -> usize {
    if a < b { a } else { b }
}
