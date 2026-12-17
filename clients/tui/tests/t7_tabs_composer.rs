mod support;

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use hutch_tui::app::{Focus, Screen};
use hutch_tui::events::AppEvent;
use hutch_tui::ui;
use hutch_tui::ui::chat::chat_geometry;
use hutch_tui::work::preferences;
use serde_json::json;
use support::approval;
use support::t3::{chat_run, keyboard_app, press, press_mod, type_text, wired};

fn add_job_chat(app: &mut hutch_tui::app::App, id: &str, title: &str) {
    let (run, mut detail) = chat_run(
        &format!("run-{id}"),
        "default",
        title,
        "completed",
        true,
        "2026-12-16T09:00:00.000Z",
    );
    detail.unmapped = vec![json!({
        "record_kind": "unmapped",
        "run_seq": 3,
        "store_seq": 3,
        "source": "hutch:channel",
        "reason": "channel message",
        "raw": {
            "job_chat_id": id,
            "title": title,
            "message": title,
            "channel": "telegram"
        }
    })];
    app.runs.push(run);
    app.work.details.insert(format!("run-{id}"), detail);
}

#[test]
fn composer_cursor_editing_handles_words_and_unicode() {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(80, 24);
    app.open_chat("main");
    app.set_composer("one two three");
    press(&mut app, KeyCode::Home);
    press_mod(&mut app, KeyCode::Right, KeyModifiers::CONTROL);
    assert_eq!(app.composer_cursor, 3);
    press_mod(&mut app, KeyCode::Delete, KeyModifiers::CONTROL);
    assert_eq!(app.composer, "one three");
    press(&mut app, KeyCode::End);
    type_text(&mut app, "!");
    assert_eq!(app.composer, "one three!");
    app.set_composer("a😀b");
    press(&mut app, KeyCode::Left);
    type_text(&mut app, "Z");
    assert_eq!(app.composer, "a😀Zb");
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.composer, "a😀b");
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.composer, "😀b");
}

#[test]
fn composer_tail_window_keeps_cursor_visible_in_chat_private_and_start() {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(80, 24);
    app.open_chat("main");
    let long = format!("{}TAILMARK", "lorem ipsum ".repeat(140));
    app.set_composer(long);
    app.composer_expanded = true;
    let geometry = chat_geometry(&app, 80, 24);
    assert_eq!(geometry.composer_y + geometry.composer_h, 23);
    for height in [24, 30, 40, 60] {
        let geometry = chat_geometry(&app, 120, height);
        assert_eq!(geometry.composer_y + geometry.composer_h, height - 1);
        assert!(geometry.composer_h >= 4);
        assert!(geometry.composer_h <= (height / 3).max(6));
    }
    let frame = ui::render(&app, 80, 24).lines();
    assert_eq!(frame.len(), 24);
    assert!(frame.iter().all(|line| line.chars().count() == 80));
    let full = frame.join("\n");
    assert!(full.contains("TAILMARK"), "{full}");
    assert!(full.contains('▌'));
    assert_eq!(
        frame
            .iter()
            .position(|line| line.contains("enter send"))
            .expect("hints"),
        geometry.composer_y + geometry.composer_h - 2
    );
    app.screen = Screen::PrivateChat;
    app.focus = Focus::Composer;
    let full = ui::render(&app, 80, 24).lines().join("\n");
    assert!(full.contains("private · not saved"));
    assert!(full.contains("TAILMARK"), "{full}");
    assert!(full.contains('▌'));
    assert!(full.contains("nothing typed here is saved"));
    app.screen = Screen::Start;
    app.focus = Focus::Composer;
    let full = ui::render(&app, 80, 24).lines().join("\n");
    assert!(full.contains("▙▀▖"), "wordmark was clipped: {full}");
    assert!(full.contains("TAILMARK"), "{full}");
    assert!(full.contains("ctrl+k commands"));
}

#[test]
fn mention_completion_replaces_only_the_token_before_the_cursor() {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(80, 24);
    app.open_chat("main");
    app.set_composer("@Sc tail");
    app.composer_cursor = 3;
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.composer, "@Scout  tail");
    assert_eq!(app.composer_cursor, 7);
}

#[test]
fn composer_focus_scroll_keeps_composer_and_updates_new_below() {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(120, 40);
    app.open_chat("main");
    let run = support::t3::main_run("run-t7-scroll", "default", "check", "completed", true, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    let body = (1..=50)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.update(AppEvent::SseRecord(json!({
        "type": "run.ended",
        "run_seq": 9,
        "store_seq": 9,
        "payload": {"content": body}
    })));
    app.focus = Focus::Composer;
    app.stream_focus = None;
    press(&mut app, KeyCode::PageUp);
    assert_eq!(app.focus, Focus::Composer);
    assert!(app.stream_focus.is_some());
    assert!(app.work.t6.stream_new_below >= 1);
    let frame = ui::render(&app, 120, 40).lines().join("\n");
    assert!(frame.contains("new below"), "{frame}");
    for _ in 0..6 {
        press(&mut app, KeyCode::PageDown);
    }
    assert_eq!(app.stream_focus, None);
    assert_eq!(app.work.t6.stream_new_below, 0);
    assert_eq!(app.focus, Focus::Composer);

    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 40,
        row: 10,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.focus, Focus::Composer);
    assert!(app.stream_focus.is_some());

    let geometry = chat_geometry(&app, 120, 40);
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: (geometry.content_x + 2) as u16,
        row: (geometry.composer_y + 1) as u16,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.focus, Focus::Composer);
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: (geometry.content_x + 2) as u16,
        row: geometry.transcript_y as u16,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.focus, Focus::Stream);
}

fn two_tab_app() -> hutch_tui::app::App {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(120, 40);
    app.open_chat("main");
    app.open_chat("job-receipts");
    app
}

#[test]
fn tabs_open_switch_persist_and_click() {
    let mut app = two_tab_app();
    assert_eq!(
        app.tab_entries()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        vec!["main", "job-receipts"]
    );
    assert_eq!(
        preferences::load_open_tabs(&app.app_data),
        Ok(vec!["main".to_string(), "job-receipts".to_string()])
    );
    let frame = ui::render(&app, 120, 40).lines();
    assert!(frame[1].contains("Main chat"), "{}", frame[1]);
    assert!(frame[1].contains("receipts cleanup"), "{}", frame[1]);
    assert!(frame[1].contains("▸"), "{}", frame[1]);
    let geometry = chat_geometry(&app, 120, 40);
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: (geometry.content_x + 1) as u16,
        row: 1,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.active_chat_id, "main");
    press_mod(&mut app, KeyCode::Tab, KeyModifiers::CONTROL);
    assert_eq!(app.active_chat_id, "job-receipts");
    press_mod(
        &mut app,
        KeyCode::Tab,
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(app.active_chat_id, "main");
    press_mod(&mut app, KeyCode::Down, KeyModifiers::ALT);
    assert_eq!(app.active_chat_id, "job-receipts");
    press_mod(&mut app, KeyCode::Up, KeyModifiers::ALT);
    assert_eq!(app.active_chat_id, "main");
    press_mod(&mut app, KeyCode::Char('2'), KeyModifiers::ALT);
    assert_eq!(app.active_chat_id, "job-receipts");
}

#[test]
fn tabs_close_reopen_pin_markers_and_never_show_private() {
    let mut app = two_tab_app();
    press_mod(&mut app, KeyCode::Char('2'), KeyModifiers::ALT);
    press_mod(
        &mut app,
        KeyCode::Char('W'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(app.screen, Screen::Chat);
    assert_eq!(app.active_chat_id, "main");
    assert!(!app.tabs.open.iter().any(|id| id == "job-receipts"));
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("closed chat tab")
    );
    press_mod(
        &mut app,
        KeyCode::Char('t'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    assert_eq!(app.active_chat_id, "job-receipts");
    assert!(app.tabs.open.iter().any(|id| id == "job-receipts"));
    press_mod(&mut app, KeyCode::Char('1'), KeyModifiers::ALT);
    press_mod(
        &mut app,
        KeyCode::Char('W'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(app.active_chat_id, "main");
    assert!(app.notice.as_deref().unwrap_or("").contains("pinned"));
    app.work.approvals = vec![approval(
        "approval-t7",
        "run-job",
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-t7",
    )];
    app.open_chat("main");
    let frame = ui::render(&app, 120, 40).lines();
    assert!(frame[1].contains('◐'), "{}", frame[1]);
    app.open_private_chat();
    assert_eq!(app.screen, Screen::PrivateChat);
    assert!(
        app.tab_entries()
            .iter()
            .all(|entry| !entry.id.contains("private") && !entry.title.contains("Private"))
    );
    assert_eq!(
        preferences::load_open_tabs(&app.app_data),
        Ok(vec!["main".to_string(), "job-receipts".to_string()])
    );
}

#[test]
fn private_long_block_scrolls_inner_lines_and_keeps_composer_fixed() {
    let mut app = support::t3::t3_app();
    app.set_viewport(120, 40);
    app.screen = Screen::PrivateChat;
    app.focus = Focus::Composer;
    app.private.model = Some(support::t4::cloud_model());
    app.private.model_loaded = true;
    app.private.prompt = "long private prompt".into();
    app.private.run = Some(support::t4::private_run_summary(
        "private-long",
        "running",
        false,
        "long private prompt",
    ));
    let body = (1..=60)
        .map(|index| format!("private line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.private.records = vec![support::t4::chunk_record(1, &body)];
    let geometry = hutch_tui::ui::private::private_geometry(&app, 120, 40).expect("geometry");
    assert_eq!(geometry.composer_y + geometry.composer_h, 39);
    app.focus = Focus::Stream;
    let last = app.private_timeline().len().saturating_sub(1);
    app.private.stream_focus = Some(last);
    press(&mut app, KeyCode::Char('j'));
    assert!(
        app.work.t6.private_inner_scroll > 0,
        "private block did not scroll internally"
    );
    let frame = ui::render(&app, 120, 40).lines();
    assert_eq!(frame.len(), 40);
    assert!(frame.iter().all(|line| line.chars().count() == 120));
    assert!(frame.join("\n").contains("private · not saved"));
    press(&mut app, KeyCode::PageUp);
    assert_eq!(app.work.t6.private_inner_scroll, 0);
}

#[test]
fn tabs_overflow_marks_hidden_tabs_and_keeps_active_visible() {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(80, 24);
    for index in 0..10 {
        add_job_chat(
            &mut app,
            &format!("job-{index}"),
            &format!("job number {index} long investigation title"),
        );
    }
    app.open_chat("main");
    for index in 0..10 {
        app.open_chat(&format!("job-{index}"));
    }
    assert_eq!(app.tab_entries().len(), 11);
    press_mod(&mut app, KeyCode::Char('6'), KeyModifiers::ALT);
    assert_eq!(app.active_chat_id, "job-4");
    let frame = ui::render(&app, 80, 24).lines();
    assert_eq!(frame.len(), 24);
    assert!(frame[1].contains('<'), "{}", frame[1]);
    assert!(frame[1].contains('>'), "{}", frame[1]);
    assert!(frame[1].contains("▸ job"), "{}", frame[1]);
    assert!(frame[1].contains("<2"), "{}", frame[1]);
    assert!(frame[1].contains("1>"), "{}", frame[1]);
}
