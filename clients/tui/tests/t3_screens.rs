mod support;

use hutch_tui::api;
use hutch_tui::app::{App, Focus, Overlay, Screen};
use hutch_tui::model::{BotView, RunDetail, RunSummary};
use hutch_tui::ui;
use hutch_tui::work::time::{format_rfc3339, parse_rfc3339_secs};
use serde_json::json;
use support::t3::*;
use support::*;

#[test]
fn model_selection_reads_live_provider_metadata() {
    let mut app = t3_app();
    let dir = temp_dir("models-live");
    write_models_fixture(&dir, "deepseek-v4-flash");
    app.set_app_data(dir);
    app.overlay = Overlay::None;
    app.open_models();
    assert_eq!(app.screen, Screen::Models);
    let view = app.work.models.as_ref().expect("models view");
    assert_eq!(view.choices.len(), 3);
    assert_eq!(view.rules.len(), 2);
    assert_eq!(view.current_label(), "deepseek-v4-flash");
    let full = text(&ui::render(&app, 120, 40));
    for label in [
        "NOW SERVING · deepseek-v4-flash",
        "DIFFICULTY ROUTER",
        "trivial · cheap → openrouter/deepseek-v4-flash",
        "AVAILABLE MODELS · connected providers",
        "OpenRouter",
        "Ollama",
        "deepseek-v4-flash",
        "claude-haiku-4.5",
        "llama3.2:3b",
        "✓",
        "no charge · local",
        "$0.09/1M in",
        "ctx 1.0M",
    ] {
        assert!(full.contains(label), "missing {label:?}\n{full}");
    }
    let compact = ui::render(&app, 80, 24);
    let compact_text = text(&compact);
    assert!(compact_text.contains("Models & Router"));
    assert!(compact_text.contains("deepseek-v4-flash"));
    for line in compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
}

#[test]
fn model_selection_shows_honest_blocked_state_for_implicit_bot() {
    let mut blocked = t3_app();
    let blocked_dir = temp_dir("models-blocked");
    write_models_fixture(&blocked_dir, "deepseek-v4-flash");
    blocked.set_app_data(blocked_dir);
    blocked.main_bot = Some(BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        face: "hutch".into(),
        ..Default::default()
    });
    blocked.bots = vec![blocked.main_bot.clone().expect("main")];
    blocked.active_bot_id = "default".into();
    blocked.open_models();
    let blocked_text = text(&ui::render(&blocked, 120, 40));
    assert!(
        blocked_text.contains("blocked: model selection needs a configured bot"),
        "{blocked_text}"
    );
    assert!(blocked_text.contains("deepseek-v4-flash"), "{blocked_text}");
    let compact_blocked = text(&ui::render(&blocked, 80, 24));
    assert!(compact_blocked.contains("blocked:"));
}

fn main_fixture_run(today_ts: &str) -> (RunSummary, RunDetail) {
    let mut main = main_run(
        "run-main",
        "default",
        "morning brief",
        "completed",
        true,
        Some(0.003),
    );
    main.created_at = today_ts.to_string();
    let detail = made_detail(
        main.clone(),
        vec![
            run_started_event(1, 1, "morning brief", "default", false),
            run_ended_event(2, 2, "3 duplicates found"),
        ],
        vec![],
    );
    (main, detail)
}

fn job_fixture_run(yesterday_ts: &str) -> (RunSummary, RunDetail) {
    let mut job = main_run(
        "run-job",
        "research",
        "cleanup receipts",
        "completed",
        true,
        Some(0.005),
    );
    job.created_at = yesterday_ts.to_string();
    let channel = json!({
        "record_kind": "unmapped",
        "run_seq": 2,
        "store_seq": 2,
        "source": "hutch:channel",
        "reason": "channel message",
        "raw": {
            "job_chat_id": "job-receipts",
            "title": "receipts cleanup",
            "message": "cleanup receipts",
            "channel": "telegram"
        }
    });
    let detail = made_detail(
        job.clone(),
        vec![
            run_started_event(1, 1, "cleanup receipts", "research", false),
            run_ended_event(3, 3, "all receipts kept"),
        ],
        vec![channel],
    );
    (job, detail)
}

fn public_fixture_app() -> (App, String) {
    let mut app = t3_app();
    let dir = temp_dir("search-memory");
    write_memory_fixture(&dir, "Keeps receipts by vendor, newest of each.");
    app.set_app_data(dir);
    let today = api::today_utc();
    let today_midnight = parse_rfc3339_secs(&format!("{today}T00:00:00Z")).expect("today");
    let yesterday_ts = format_rfc3339(today_midnight - 86_400 + 36_000);
    let (main, main_detail) = main_fixture_run(&format!("{today}T09:15:00.000Z"));
    let (job, job_detail) = job_fixture_run(&yesterday_ts);
    app.runs = vec![main, job];
    app.work.details.insert("run-main".into(), main_detail);
    app.work.details.insert("run-job".into(), job_detail);
    app.active_chat_id = "main".into();
    (app, today)
}

#[test]
fn history_groups_saved_chats_and_omits_private_chats() {
    let (mut app, _today) = public_fixture_app();
    app.open_history();
    assert_eq!(app.screen, Screen::History);
    assert_eq!(app.history_chats().len(), 2);
    let history = text(&ui::render(&app, 120, 40));
    for label in [
        "2 saved chats · private chats are never listed",
        "TODAY",
        "Main chat",
        "YESTERDAY",
        "Scout · receipts cleanup",
        "search history",
    ] {
        assert!(history.contains(label), "missing {label:?}\n{history}");
    }
    let compact = ui::render(&app, 80, 24);
    let compact_text = text(&compact);
    assert!(compact_text.contains("History"));
    assert!(compact_text.contains("Main chat"));
    for line in compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
}

#[test]
fn search_groups_public_results_and_memory() {
    let (mut app, _today) = public_fixture_app();
    app.open_search();
    assert_eq!(app.screen, Screen::Search);
    app.work.search_query = "receipts".into();
    app.refresh_search();
    assert_eq!(app.work.search_result.total, 4);
    let search = text(&ui::render(&app, 120, 40));
    for label in [
        "Search",
        "chats · bots · runs · memory · private never appears",
        "CHATS (1)",
        "Scout · receipts cleanup",
        "all receipts kept",
        "RUNS (1)",
        "cleanup receipts",
        "MEMORY (2)",
        "About you",
        "Hutch memory",
    ] {
        assert!(search.contains(label), "missing {label:?}\n{search}");
    }
    let search_compact = ui::render(&app, 80, 24);
    for line in search_compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
    app.work.search_query = "no-such-public-thing".into();
    app.refresh_search();
    let none = text(&ui::render(&app, 120, 40));
    assert!(none.contains("No matches"), "{none}");
    assert!(none.contains("Private chats are never searched."), "{none}");
    app.work.search_query = "receipts".into();
    app.refresh_search();
    app.overlay = Overlay::Memory {
        index: 0,
        scroll: 0,
    };
    let memory = text(&ui::render(&app, 120, 40));
    assert!(memory.contains("Memory · About you"), "{memory}");
    assert!(
        memory.contains("Keeps receipts by vendor, newest of each."),
        "{memory}"
    );
}

#[test]
fn palette_overlay_renders_working_commands_without_private_chats() {
    let (mut app, _today) = public_fixture_app();
    app.open_chat("main");
    app.overlay = Overlay::Palette {
        filter: String::new(),
        selected: 0,
    };
    let palette = text(&ui::render(&app, 120, 40));
    for label in [
        "command",
        "chat",
        "bot",
        "Go to: Assistants",
        "Go to: All bots",
        "Go to: Runs in this chat",
        "Go to: Chat history",
        "Go to: Search",
        "Model selection",
        "New chat",
        "Help",
        "Quit",
    ] {
        assert!(palette.contains(label), "missing {label:?}\n{palette}");
    }
    assert!(!palette.contains("private"), "{palette}");
    let palette_compact = ui::render(&app, 80, 24);
    for line in palette_compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
}

#[test]
fn help_overlay_renders_context_keys_and_never_promises_dead_keys() {
    let (mut app, _today) = public_fixture_app();
    app.open_chat("main");
    app.overlay = Overlay::Help;
    app.screen = Screen::Chat;
    app.focus = Focus::Composer;
    app.work.help_scroll = 0;
    let help = text(&ui::render(&app, 120, 40));
    for label in [
        "Keyboard",
        "Composer",
        "Stream and runs",
        "Approvals",
        "ctrl+k",
        "ctrl+p",
        "ctrl+n",
        "ctrl+g",
        "ctrl+m",
        "ctrl+shift+t",
        "esc",
        "send",
    ] {
        assert!(help.contains(label), "missing {label:?}\n{help}");
    }
    assert!(!help.contains("ctrl+shift+a"), "{help}");
    assert!(!help.contains("ctrl+shift+p"), "{help}");
    assert!(!help.contains("posture switcher"), "{help}");
    let help_compact = ui::render(&app, 80, 24);
    for line in help_compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
    app.screen = Screen::Search;
    let search_help = text(&ui::render(&app, 120, 40));
    assert!(search_help.contains("Search"), "{search_help}");
    assert!(search_help.contains("type in search"), "{search_help}");
    assert!(
        search_help.contains("open the result in place"),
        "{search_help}"
    );
    assert!(!search_help.contains("Stream and runs"), "{search_help}");
}

#[test]
fn new_screens_show_the_minimum_size_notice_below_80x24() {
    for screen in [
        Screen::Assistants,
        Screen::AllBots,
        Screen::Runs,
        Screen::Models,
        Screen::History,
        Screen::Search,
    ] {
        let mut app = t3_app();
        app.screen = screen;
        let small = text(&ui::render(&app, 79, 23));
        assert!(
            small.contains("Hutch needs at least 80 by 24 cells"),
            "{screen:?}: {small}"
        );
    }
}

#[test]
fn every_t3_screen_renders_compactly_at_80x24() {
    let (mut app, _today) = public_fixture_app();
    let models_dir = temp_dir("models-compact");
    write_models_fixture(&models_dir, "deepseek-v4-flash");
    app.app_data = models_dir;
    let screens = [
        Screen::Assistants,
        Screen::AllBots,
        Screen::Runs,
        Screen::Models,
        Screen::History,
        Screen::Search,
    ];
    for screen in screens {
        app.screen = screen;
        app.overlay = Overlay::None;
        if screen == Screen::Models {
            app.refresh_models();
        }
        let buffer = ui::render(&app, 80, 24);
        assert_eq!((buffer.width, buffer.height), (80, 24));
        let out = text(&buffer);
        assert!(!out.contains("THIS CHAT"), "{screen:?}: {out}");
        assert!(!out.contains("Hutch needs at least"), "{screen:?}: {out}");
        for line in buffer.lines() {
            assert_eq!(line.chars().count(), 80, "{screen:?}: {line}");
        }
    }
}

#[test]
fn all_t3_screens_render_at_120x40_without_line_overflow() {
    let (mut app, _today) = public_fixture_app();
    let models_dir = temp_dir("models-wide");
    write_models_fixture(&models_dir, "deepseek-v4-flash");
    app.app_data = models_dir;
    for screen in [
        Screen::Assistants,
        Screen::AllBots,
        Screen::Runs,
        Screen::Models,
        Screen::History,
        Screen::Search,
    ] {
        app.screen = screen;
        app.overlay = Overlay::None;
        if screen == Screen::Models {
            app.refresh_models();
        }
        let buffer = ui::render(&app, 120, 40);
        assert_eq!((buffer.width, buffer.height), (120, 40));
        for line in buffer.lines() {
            assert_eq!(line.chars().count(), 120, "{screen:?}: {line}");
        }
    }
}
