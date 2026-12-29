mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::{App, Focus, Overlay};
use hutch_tui::events::AppEvent;
use hutch_tui::model::{Caps, CapsView, DaemonStatus, SpendSummary};
use hutch_tui::ui;
use serde_json::json;
use support::t3::{keyboard_app, press, type_text};

fn assert_clean_frame(app: &App, width: usize, height: usize, needles: &[&str]) -> String {
    let buffer = ui::render(app, width, height);
    let lines = buffer.lines();
    assert_eq!(lines.len(), height, "row count at {width}x{height}");
    for (idx, line) in lines.iter().enumerate() {
        assert_eq!(
            line.chars().count(),
            width,
            "row {idx} width at {width}x{height}: {line}"
        );
    }
    let full = lines.join("\n");
    assert!(
        !full.contains('\u{FFFD}'),
        "replacement char at {width}x{height}"
    );
    for needle in needles {
        assert!(
            full.contains(needle),
            "missing {needle:?} at {width}x{height}\n{full}"
        );
    }
    full
}

#[test]
fn sidebar_sharp_borders_and_responsive_sizes() {
    let mut app = keyboard_app();
    app.open_chat("main");
    let wide = assert_clean_frame(
        &app,
        120,
        40,
        &[
            "+ New chat",
            "◇ Private chat",
            "GO TO",
            "BOTS",
            "CHATS",
            "THIS CHAT",
            "posture: ask",
            "┌",
            "┐",
            "└",
            "┘",
        ],
    );
    assert!(
        !wide.contains('╭') && !wide.contains('╯'),
        "sharp corners:\n{wide}"
    );
    assert_clean_frame(&app, 80, 24, &["Hutch", "ask"]);
    assert_clean_frame(&app, 70, 20, &["at least 80 by 24"]);
}

#[test]
fn status_bar_and_edge_case_banners_render() {
    let mut app = keyboard_app();
    app.open_chat("main");
    app.channel_connected = false;
    app.status = Some(DaemonStatus {
        state: "stopped".into(),
        ..Default::default()
    });
    assert_clean_frame(
        &app,
        120,
        40,
        &["daemon offline · paused", "DAEMON STOPPED"],
    );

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
    assert_clean_frame(&app, 120, 40, &["CAP", "DAILY SPEND CAP REACHED"]);

    app.spend.as_mut().expect("spend").today_usd = Some(0.31);
    app.focus = Focus::Stream;
    app.work.t6.stream_new_below = 2;
    assert_clean_frame(&app, 120, 40, &["2 new below"]);
}

#[test]
fn help_grid_themes_settings_and_palette_frames() {
    let mut app = keyboard_app();
    app.open_chat("main");
    app.overlay = Overlay::Help;
    assert_clean_frame(
        &app,
        120,
        40,
        &["Keyboard", "Approvals:", "ctrl+shift+a", "ctrl+shift+p"],
    );
    assert_clean_frame(&app, 80, 24, &["Keyboard"]);

    app.overlay = Overlay::Palette {
        filter: String::new(),
        selected: 0,
    };
    assert_clean_frame(&app, 120, 40, &["command", "chat", "bot"]);
    assert_clean_frame(&app, 70, 20, &["at least 80 by 24"]);

    app.overlay = Overlay::None;
    app.open_themes();
    assert_clean_frame(&app, 120, 40, &["THEMES", "LIVE PREVIEW", "1-6 · tab next"]);
    assert_clean_frame(&app, 80, 24, &["THEMES"]);

    app.open_settings();
    press(&mut app, KeyCode::Char('g'));
    assert_clean_frame(
        &app,
        120,
        40,
        &[
            "1 General",
            "2 Models",
            "3 Providers",
            "4 Themes",
            "5 Policy",
            "Main assistant",
            "Approval posture",
            "Standing rules",
            "Keybindings",
        ],
    );
}

#[test]
fn bot_settings_new_bot_assistants_models_and_all_bots_frames() {
    let mut app = keyboard_app();
    app.open_assistants(None);
    assert_clean_frame(&app, 120, 40, &["Assistants", "c settings", "n new bot"]);
    assert_clean_frame(&app, 80, 24, &["Assistants"]);

    app.open_bot_settings("research");
    assert_clean_frame(
        &app,
        120,
        40,
        &[
            "Assistants › Scout · settings",
            "Scout",
            "Resident face",
            "Zero data retention",
            "d duplicate",
        ],
    );
    assert_clean_frame(&app, 80, 24, &["Scout · settings"]);

    app.open_new_bot_overlay();
    assert_clean_frame(
        &app,
        120,
        40,
        &[
            "New assistant · create bot",
            "Resident face",
            "enter create",
        ],
    );
    assert_clean_frame(&app, 70, 20, &["at least 80 by 24"]);

    app.overlay = Overlay::None;
    app.open_models();
    assert_clean_frame(
        &app,
        120,
        40,
        &["1 General", "2 Models", "p pin", "s next run"],
    );

    app.open_all_bots();
    assert_clean_frame(
        &app,
        120,
        40,
        &["1 All", "2 Active", "3 Needs you", "4 Errors"],
    );
}

#[test]
fn pickers_and_mentions_render_cleanly() {
    let mut app = keyboard_app();
    app.open_model_picker(true);
    assert_clean_frame(
        &app,
        120,
        40,
        &[
            "Model for next run",
            "deepseek-v4-flash",
            "Unknown stays unknown",
        ],
    );
    assert_clean_frame(&app, 80, 24, &["Model for next run"]);

    app.open_posture_switcher();
    assert_clean_frame(
        &app,
        120,
        40,
        &[
            "Permission posture",
            "Ask",
            "Reads free",
            "Reads and writes free",
        ],
    );
    assert_clean_frame(&app, 70, 20, &["at least 80 by 24"]);

    app.overlay = Overlay::None;
    app.open_chat("main");
    type_text(&mut app, "@");
    assert_clean_frame(&app, 120, 40, &["ADDRESS A BOT", "@Hutch", "@Scout"]);
    app.composer.clear();
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Char('m'));
    assert_clean_frame(&app, 120, 40, &["SLASH ACTIONS (/)", "/model"]);
}

#[test]
fn clarifying_questions_render_pending_and_answered() {
    let mut app = keyboard_app();
    app.open_chat("main");
    app.update(AppEvent::SseRecord(json!({
        "type": "run.question",
        "run_seq": 20,
        "store_seq": 20,
        "payload": {
            "question_id": "q-render",
            "bot_name": "Scout",
            "prompt": "Which folder should Scout archive?",
            "required": true,
            "options": [
                {"label": "2026-Q4", "detail": "Latest quarter", "recommended": true},
                {"label": "2026-Q3", "detail": "Previous quarter"}
            ]
        }
    })));
    assert_clean_frame(
        &app,
        120,
        40,
        &[
            "? 1 question · Scout waiting",
            "CLARIFYING QUESTION",
            "Which folder",
            "1 2026-Q4 (Recommended)",
            "3 Other",
        ],
    );
    app.update(AppEvent::SseRecord(json!({
        "type": "question.answered",
        "run_seq": 21,
        "store_seq": 21,
        "payload": {
            "question_id": "q-render",
            "bot_name": "Scout",
            "prompt": "Which folder should Scout archive?",
            "answer": "2026-Q4"
        }
    })));
    assert_clean_frame(&app, 120, 40, &["✓ Answered", "2026-Q4", "e edit"]);
}
