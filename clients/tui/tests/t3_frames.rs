mod support;

use hutch_tui::app::{App, Overlay, Screen};
use hutch_tui::model::RunSummary;
use hutch_tui::ui;
use hutch_tui::work::chats::PRIVATE_LABEL;
use hutch_tui::work::handoff::HandoffItem;
use serde_json::{Value, json};
use support::t3::*;
use support::*;

fn privacy_app() -> App {
    let mut app = t3_app();
    let public = main_run(
        "run-pub",
        "default",
        "public receipts cleanup",
        "completed",
        true,
        Some(0.012),
    );
    let public_detail = made_detail(
        public.clone(),
        vec![
            run_started_event(1, 1, "public receipts cleanup", "default", false),
            run_ended_event(2, 2, "3 duplicates found"),
        ],
        vec![],
    );
    let secret = "Salary negotiation notes for the private chat";
    let mut private = main_run(
        "run-priv",
        "default",
        secret,
        "completed",
        true,
        Some(0.002),
    );
    private.session_id = Some("sess-priv".into());
    let private_detail = made_detail(
        private.clone(),
        vec![
            run_started_event(1, 1, secret, "default", true),
            run_ended_event(2, 2, "private reply says top secret"),
        ],
        vec![],
    );
    app.runs = vec![public, private];
    app.work.details.insert("run-pub".into(), public_detail);
    app.work.details.insert("run-priv".into(), private_detail);
    app.screen = Screen::Chat;
    app.active_chat_id = "main".into();
    app
}

const SECRET: &str = "Salary negotiation notes for the private chat";

#[test]
fn private_chat_is_redacted_in_projection_and_switcher() {
    let mut app = privacy_app();
    let chats = app.chats();
    let private = chats
        .iter()
        .find(|chat| chat.is_private())
        .expect("private chat");
    assert_eq!(private.title, PRIVATE_LABEL);
    assert_eq!(app.public_chats().len(), 1);
    let debug_chats = format!("{chats:?}");
    assert!(!debug_chats.contains(SECRET), "{debug_chats}");
    assert!(!debug_chats.contains("run-priv"), "{debug_chats}");
    assert!(!debug_chats.contains("private reply"), "{debug_chats}");

    app.overlay = Overlay::Switcher {
        filter: String::new(),
        selected: 0,
    };
    let switcher = text(&ui::render(&app, 120, 40));
    assert!(switcher.contains(PRIVATE_LABEL), "{switcher}");
    assert!(switcher.contains("no preview"), "{switcher}");
    assert!(!switcher.contains(SECRET), "{switcher}");
    assert!(!switcher.contains("run-priv"), "{switcher}");
    assert!(!switcher.contains("sess-priv"), "{switcher}");
    assert!(!switcher.contains("private reply"), "{switcher}");
}

#[test]
fn private_chat_never_appears_in_history_search_or_palette() {
    let mut app = privacy_app();
    app.overlay = Overlay::None;
    app.screen = Screen::History;
    app.work.history_filter.clear();
    let history = text(&ui::render(&app, 120, 40));
    assert!(history.contains("1 saved chats"), "{history}");
    assert!(!history.contains(SECRET), "{history}");
    assert!(!history.contains("run-priv"), "{history}");
    assert!(!history.contains(PRIVATE_LABEL), "{history}");

    app.screen = Screen::Search;
    app.work.search_query.clear();
    app.refresh_memory();
    app.refresh_search();
    app.work.search_query = "duplicates".into();
    app.refresh_search();
    assert_eq!(app.work.search_result.total, 1);
    let search = text(&ui::render(&app, 120, 40));
    assert!(search.contains("CHATS (1)"), "{search}");
    assert!(!search.contains(SECRET), "{search}");
    assert!(!search.contains("private reply"), "{search}");
    assert!(!search.contains(PRIVATE_LABEL), "{search}");

    app.work.search_query = "negotiation".into();
    app.refresh_search();
    assert_eq!(app.work.search_result.total, 0);
    let no_match = text(&ui::render(&app, 120, 40));
    assert!(no_match.contains("No matches"), "{no_match}");
    assert!(!no_match.contains(SECRET), "{no_match}");
    assert!(!no_match.contains(PRIVATE_LABEL), "{no_match}");
    assert!(!no_match.contains("run-priv"), "{no_match}");

    app.screen = Screen::Chat;
    app.overlay = Overlay::Palette {
        filter: String::new(),
        selected: 0,
    };
    let palette = text(&ui::render(&app, 120, 40));
    assert!(palette.contains("Main chat"), "{palette}");
    assert!(!palette.contains(SECRET), "{palette}");
    assert!(!palette.contains("run-priv"), "{palette}");
    assert!(!palette.contains(PRIVATE_LABEL), "{palette}");
}

fn handoff_detail() -> (RunSummary, hutch_tui::model::RunDetail, Value) {
    let run = main_run(
        "run-handoff",
        "research",
        "receipts cleanup",
        "completed",
        true,
        Some(0.004),
    );
    let raw = json!({
        "from_chat": "main",
        "to_bot": "research",
        "task": "receipts cleanup",
        "items": [
            {"id": "item-1", "label": "the November receipts folder", "content": "~/notes/receipts"},
            {"id": "item-2", "label": "your rule: keep the newest of each vendor", "content": "rule body"},
            {"id": "item-3", "label": "the duplicate list from run 11", "content": "duplicate rows"}
        ]
    });
    let unmapped = vec![json!({
        "record_kind": "unmapped",
        "run_seq": 3,
        "store_seq": 3,
        "source": "hutch:handoff",
        "reason": "job-chat hand-off",
        "raw": raw.clone()
    })];
    let detail = made_detail(
        run.clone(),
        vec![
            run_started_event(1, 1, "receipts cleanup", "research", false),
            run_ended_event(4, 4, "done"),
        ],
        unmapped,
    );
    (run, detail, raw)
}

fn declared_items(raw: &Value) -> Vec<HandoffItem> {
    raw["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| HandoffItem {
            id: item["id"].as_str().unwrap_or("").into(),
            label: item["label"].as_str().unwrap_or("").into(),
            content: item["content"].as_str().unwrap_or("").into(),
        })
        .collect()
}

fn handoff_app() -> (App, Value) {
    let (run, detail, raw) = handoff_detail();
    let mut app = t3_app();
    app.runs = vec![run];
    app.work.details.insert("run-handoff".into(), detail);
    let chats = app.chats();
    let chat = chats
        .iter()
        .find(|chat| chat.handoff.is_some())
        .expect("handoff chat");
    assert_eq!(chat.bot_id, "research");
    assert_eq!(chat.title, "receipts cleanup");
    app.open_chat(&chat.id);
    assert_eq!(app.screen, Screen::Chat);
    (app, raw)
}

#[test]
fn handoff_card_lists_exactly_the_declared_items_in_order() {
    let (app, raw) = handoff_app();
    let handoff = app.current_chat_handoff().expect("loaded handoff");
    let declared = declared_items(&raw);
    assert_eq!(handoff.items, declared);
    assert_eq!(handoff.from_chat, "main");
    assert_eq!(handoff.to_bot, "research");
    assert_eq!(handoff.task, "receipts cleanup");

    let lines = ui::handoff::card_lines(&app, &handoff, 88);
    assert_eq!(lines.len(), declared.len() + 2);
    let bullets: Vec<String> = lines
        .iter()
        .filter_map(|line| {
            let text: String = line.iter().map(|span| span.text.as_str()).collect();
            text.strip_prefix("· ").map(str::to_string)
        })
        .collect();
    let labels: Vec<String> = declared.iter().map(|item| item.label.clone()).collect();
    assert_eq!(bullets, labels);
}

#[test]
fn handoff_card_renders_wide_and_compact_with_only_declared_labels() {
    let (app, raw) = handoff_app();
    let declared = declared_items(&raw);
    let full = text(&ui::render(&app, 120, 40));
    assert!(full.contains("Job chat · receipts cleanup"), "{full}");
    assert!(full.contains("Started from Main chat"), "{full}");
    assert!(full.contains("HANDED OFF FROM MAIN CHAT"), "{full}");
    assert!(full.contains("only what is listed was passed"), "{full}");
    assert!(
        full.contains("Nothing else from the main chat came with it."),
        "{full}"
    );
    for item in &declared {
        assert_eq!(full.matches(&item.label).count(), 1, "{full}");
        assert!(!full.contains(&item.content), "{full}");
    }
    let compact = ui::render(&app, 80, 24);
    let compact_text = text(&compact);
    for item in &declared {
        assert!(compact_text.contains(&item.label), "{compact_text}");
    }
    for line in compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
}

fn runs_screen_app() -> App {
    let mut app = t3_app();
    let runs = vec![
        main_run(
            "run-known",
            "default",
            "delete-list prep",
            "running",
            false,
            Some(0.0031),
        ),
        main_run(
            "run-unknown",
            "default",
            "folder scan",
            "completed",
            true,
            None,
        ),
        main_run(
            "run-interrupted",
            "default",
            "interrupted work",
            "interrupted",
            true,
            Some(0.001),
        ),
        main_run(
            "run-cancelled",
            "default",
            "cancelled work",
            "cancelled",
            true,
            None,
        ),
    ];
    app.runs = runs.clone();
    for run in &runs {
        let detail = made_detail(
            run.clone(),
            vec![
                run_started_event(1, 1, &run.prompt, "default", false),
                run_ended_event(2, 2, "finished"),
            ],
            vec![],
        );
        app.work.details.insert(run.id.clone(), detail);
    }
    app.active_chat_id = "main".into();
    app.screen = Screen::Runs;
    app.work.runs_selected = 0;
    app
}

#[test]
fn runs_screen_keeps_unknown_cost_unknown_and_labels_interrupted_and_cancelled() {
    let app = runs_screen_app();
    let full = text(&ui::render(&app, 120, 40));
    assert!(full.contains("Runs in this chat · 4"), "{full}");
    assert!(full.contains("$0.0031"), "{full}");
    assert!(full.contains("cost unknown"), "{full}");
    assert!(!full.contains("$0.0000"), "{full}");
    assert!(full.contains("interrupted"), "{full}");
    assert!(full.contains("cancelled"), "{full}");
    let interrupted_line = full
        .lines()
        .find(|line| line.contains("interrupted work"))
        .expect("interrupted row");
    assert!(
        interrupted_line.contains("interrupted"),
        "{interrupted_line}"
    );
    assert!(!interrupted_line.contains("done"), "{interrupted_line}");
    let cancelled_line = full
        .lines()
        .find(|line| line.contains("cancelled work"))
        .expect("cancelled row");
    assert!(cancelled_line.contains("cancelled"), "{cancelled_line}");
    let compact = ui::render(&app, 80, 24);
    for line in compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
}
