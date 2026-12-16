mod support;

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use hutch_tui::app::{Focus, Overlay, Screen};
use hutch_tui::events::{AppEvent, InputEvent, WorkerCommand};
use hutch_tui::transcript::ItemKind;
use hutch_tui::work::AllBotsFilter;
use serde_json::json;
use support::t3::{drain, keyboard_app, main_run, press, wired};

fn send_prompt_text(cmd: &WorkerCommand) -> Option<(&str, &str)> {
    match cmd {
        WorkerCommand::SendPrompt { bot_id, prompt, .. } => {
            Some((bot_id.as_str(), prompt.as_str()))
        }
        _ => None,
    }
}

fn long_ended_record() -> serde_json::Value {
    let lines: Vec<String> = (1..=50).map(|i| format!("long line {i}")).collect();
    json!({ "type": "run.ended", "run_seq": 9, "store_seq": 9, "payload": { "content": lines.join("\n") } })
}

fn sample_question(id: &str, prompt: &str, seq: u64) -> serde_json::Value {
    json!({
        "type": "run.question",
        "run_seq": seq,
        "store_seq": seq,
        "payload": {
            "question_id": id,
            "bot_name": "Hutch",
            "prompt": prompt,
            "required": true,
            "options": [
                {"label": "Move to trash", "detail": "Recoverable", "recommended": true},
                {"label": "Keep all", "detail": "No deletion"}
            ]
        }
    })
}

#[test]
fn follow_rule_all_bots_filters_and_sidebar_clicks() {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(120, 40);
    app.open_chat("main");
    app.update(AppEvent::SseRecord(json!({
        "type": "run.started",
        "run_seq": 10,
        "store_seq": 10,
        "payload": {"prompt": "check stream", "bot_id": "default", "private": false}
    })));
    app.update(AppEvent::SseRecord(long_ended_record()));
    app.focus = Focus::Stream;
    app.stream_focus = Some(0);
    app.update(AppEvent::SseRecord(json!({
        "type": "run.started",
        "run_seq": 12,
        "store_seq": 12,
        "payload": {"prompt": "new follow item", "bot_id": "default", "private": false}
    })));
    assert!(app.work.t6.stream_new_below >= 1);
    press(&mut app, KeyCode::Char('g'));
    assert_eq!(app.work.t6.stream_new_below, 0);

    app.open_all_bots();
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(app.work.t6.allbots_filter, AllBotsFilter::NeedsYou);

    app.handle_input(InputEvent::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 4,
        row: 1,
        modifiers: KeyModifiers::NONE,
    }));
    assert!(matches!(app.overlay, Overlay::NewChat { .. }));
    app.overlay = Overlay::None;
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 4,
        row: 37,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.screen, Screen::Settings);
}

#[test]
fn inner_block_scroll_and_mouse_wheel() {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(120, 40);
    app.open_chat("main");
    let run = main_run("run-t6-s", "default", "check", "completed", true, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    app.update(AppEvent::SseRecord(long_ended_record()));
    app.focus = Focus::Stream;
    let idx = app
        .timeline()
        .iter()
        .rposition(|i| matches!(i.kind, ItemKind::Assistant(_)))
        .expect("assistant");
    app.stream_focus = Some(idx);
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.work.t6.stream_inner_scroll, 1);
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 40,
        row: 10,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.work.t6.stream_inner_scroll, 0);
}

#[test]
fn question_preset_and_custom_answers_dispatch() {
    let (mut app, rx) = wired(keyboard_app());
    app.set_viewport(120, 40);
    app.open_chat("main");
    let run1 = main_run("run-t6-q1", "default", "check", "completed", true, None);
    app.update(AppEvent::RunCreated(Ok(run1)));
    app.update(AppEvent::SseRecord(sample_question(
        "q-1",
        "Archive duplicates?",
        10,
    )));
    app.focus = Focus::Stream;
    let q_idx = app
        .timeline()
        .iter()
        .rposition(|i| matches!(i.kind, ItemKind::Question(_)))
        .expect("q1");
    app.stream_focus = Some(q_idx);
    press(&mut app, KeyCode::Char('1'));
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|c| send_prompt_text(c) == Some(("default", "Move to trash")))
    );

    app.sending = false;
    let run2 = main_run("run-t6-q2", "default", "check2", "completed", true, None);
    app.update(AppEvent::RunCreated(Ok(run2)));
    app.update(AppEvent::SseRecord(sample_question(
        "q-2",
        "Pick backup policy?",
        11,
    )));
    let q_idx2 = app
        .timeline()
        .iter()
        .rposition(|i| matches!(i.kind, ItemKind::Question(_)))
        .expect("q2");
    app.focus = Focus::Stream;
    app.stream_focus = Some(q_idx2);
    press(&mut app, KeyCode::Char('3'));
    assert!(app.work.t6.question_typing_custom);
    for ch in "Skip backups?".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|c| send_prompt_text(c) == Some(("default", "Skip backups?")))
    );
    assert!(!app.work.t6.question_typing_custom);
    assert!(app.work.t6.question_custom.is_empty());
}

#[test]
fn page_keys_reset_inner_scroll_and_multi_question_counts() {
    let (mut app, _rx) = wired(keyboard_app());
    app.set_viewport(120, 40);
    app.open_chat("main");
    let run = main_run("run-t6-pg", "default", "check", "completed", true, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    app.update(AppEvent::SseRecord(sample_question(
        "q-a",
        "First question?",
        10,
    )));
    app.update(AppEvent::SseRecord(sample_question(
        "q-b",
        "Second question?",
        11,
    )));
    let frame = hutch_tui::ui::render(&app, 120, 40).lines().join("\n");
    assert!(frame.contains("1 of 2"), "{frame}");
    assert!(frame.contains("2 of 2"), "{frame}");

    let run2 = main_run("run-t6-pg2", "default", "check2", "completed", true, None);
    app.update(AppEvent::RunCreated(Ok(run2)));
    app.update(AppEvent::SseRecord(long_ended_record()));
    app.update(AppEvent::SseRecord(sample_question(
        "q-c",
        "Follow up?",
        12,
    )));
    app.focus = Focus::Stream;
    let a_idx = app
        .timeline()
        .iter()
        .rposition(|i| matches!(i.kind, ItemKind::Assistant(_)))
        .expect("assistant");
    app.stream_focus = Some(a_idx);
    app.work.t6.stream_inner_scroll = 3;
    press(&mut app, KeyCode::PageUp);
    assert_eq!(app.work.t6.stream_inner_scroll, 0);
    assert!(app.work.t6.stream_new_below >= 1);
    press(&mut app, KeyCode::PageDown);
    assert_eq!(app.work.t6.stream_new_below, 0);
}
