mod support;

use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::events::AppEvent;
use hutch_tui::ui;
use serde_json::json;
use support::t3::*;
use support::t4::cloud_model;
use support::t5::*;
use support::t5_data::*;
use support::*;

const SCREENS: [&str; 20] = [
    "start",
    "first-run",
    "chat",
    "activity",
    "run-detail",
    "coding",
    "assistants",
    "all-bots",
    "runs",
    "models",
    "history",
    "search",
    "themes",
    "settings",
    "providers",
    "routines",
    "files",
    "feed",
    "private",
    "bot-settings",
];

fn prepared_app() -> App {
    let mut app = keyboard_app();
    let dir = app.app_data.clone();
    write_provider_fixture(&dir);
    write_drafts_fixture(&dir);
    write_watchers_config(&dir);
    write_store_records(&dir, &routine_records());
    app.providers = Some(provider_keys_fixture());
    app.bots.push(routine_bot());
    app.update(AppEvent::Brief(Ok(brief_value())));
    app.update(AppEvent::Digest(Ok(digest_value())));
    app.update(AppEvent::Rules(Ok(vec![rule(
        "rule-1", "read", "~/docs", 2,
    )])));
    app
}

fn open_screen(app: &mut App, name: &str) {
    app.overlay = hutch_tui::app::Overlay::None;
    app.focus = Focus::Composer;
    match name {
        "start" => {
            app.screen = Screen::Start;
        }
        "first-run" => {
            app.screen = Screen::FirstRun;
        }
        "chat" => app.open_chat("main"),
        "activity" => app.open_activity(),
        "run-detail" => app.open_run_detail("run-main"),
        "coding" => app.open_coding("run-main"),
        "assistants" => app.open_assistants(None),
        "all-bots" => app.open_all_bots(),
        "runs" => app.open_runs(),
        "models" => app.open_models(),
        "history" => app.open_history(),
        "search" => {
            app.open_search();
            app.work.search_query = "receipts".into();
            app.refresh_search();
        }
        "themes" => app.open_themes(),
        "settings" => app.open_settings(),
        "providers" => app.open_providers(),
        "routines" => app.open_routines(),
        "files" => app.open_files(),
        "feed" => app.open_feed(),
        "private" => {
            app.open_private_chat();
            app.private.model = Some(cloud_model());
            app.private.model_loaded = true;
            app.private.model_error = None;
            app.private.loading_model = false;
        }
        "bot-settings" => app.open_bot_settings("research"),
        other => panic!("unknown screen fixture {other}"),
    }
}

fn assert_clean_frame(app: &App, label: &str, width: usize, height: usize) {
    let buffer = ui::render(app, width, height);
    assert_eq!(
        (buffer.width, buffer.height),
        (width, height),
        "{label} buffer size"
    );
    let lines = buffer.lines();
    assert_eq!(lines.len(), height, "{label} rows at {width}x{height}");
    for (row, line) in lines.iter().enumerate() {
        assert_eq!(
            line.chars().count(),
            width,
            "{label} row {row} width at {width}x{height}: {line}"
        );
        assert!(
            !line.contains('\u{FFFD}'),
            "{label} replacement char at {width}x{height} row {row}"
        );
    }
    assert!(
        !lines.iter().all(|line| line.trim().is_empty()),
        "{label} rendered an empty frame at {width}x{height}"
    );
}

#[test]
fn every_screen_renders_cleanly_from_compact_to_ultrawide() {
    let mut app = prepared_app();
    for name in SCREENS {
        open_screen(&mut app, name);
        for (width, height) in [(80, 24), (120, 40), (200, 60)] {
            assert_clean_frame(&app, name, width, height);
        }
    }
}

#[test]
fn overlays_render_cleanly_at_compact_and_wide_sizes() {
    let mut app = prepared_app();
    app.open_feed();
    app.update(AppEvent::FeedInstructions(Ok(serde_json::from_value(
        json!({
            "exists": true,
            "content": "Design jobs near me\nFree meetups this week",
            "updated_at": "2026-12-23T01:00:00Z",
            "versions": [
                {"id": "v-2", "label": "First draft", "saved_at": "2026-12-23T01:00:00Z"},
                {"id": "v-1", "label": "Starter", "saved_at": "2026-12-22T01:00:00Z"}
            ]
        }),
    )
    .expect("instructions"))));
    let overlays = [
        ("help", hutch_tui::app::Overlay::Help),
        (
            "palette",
            hutch_tui::app::Overlay::Palette {
                filter: String::new(),
                selected: 0,
            },
        ),
        (
            "feed-editor",
            hutch_tui::app::Overlay::FeedEditor {
                content: "Design jobs near me\nFree meetups".into(),
                label: "Draft".into(),
                cursor: 0,
                field: hutch_tui::work::FeedEditorField::Content,
                version_selected: 0,
                error: None,
            },
        ),
        ("engine", hutch_tui::app::Overlay::Engine { selected: 0 }),
        (
            "provider-key",
            hutch_tui::app::Overlay::ProviderKey {
                provider: "openrouter".into(),
                input: "secret".into(),
                error: None,
            },
        ),
        (
            "private-model",
            hutch_tui::app::Overlay::PrivateModelPicker {
                filter: String::new(),
                selected: 0,
            },
        ),
    ];
    for (name, overlay) in overlays {
        app.overlay = overlay;
        for (width, height) in [(80, 24), (120, 40), (200, 60)] {
            assert_clean_frame(&app, name, width, height);
        }
    }
}

#[test]
fn below_minimum_size_shows_the_notice_without_clipping() {
    let mut app = prepared_app();
    open_screen(&mut app, "chat");
    let compact = ui::render(&app, 79, 23);
    let frame = text(&compact);
    assert!(frame.contains("at least 80 by 24"), "{frame}");
    assert_eq!(compact.lines().len(), 23);
}
