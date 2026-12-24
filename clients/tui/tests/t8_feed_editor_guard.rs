mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::{App, Overlay};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::theme::Role;
use hutch_tui::ui;
use hutch_tui::work::feed::FeedInstructionsView;
use serde_json::json;
use support::t3::*;
use support::t5::*;
use support::t5_data::brief_value;
use support::*;

fn view(content: &str) -> FeedInstructionsView {
    serde_json::from_value(json!({
        "exists": true,
        "content": content,
        "updated_at": "2026-12-23T01:00:00Z",
        "versions": [
            {"id": "v-2", "label": "First draft", "saved_at": "2026-12-23T01:00:00Z"},
            {"id": "v-1", "label": "Starter", "saved_at": "2026-12-22T01:00:00Z"}
        ]
    }))
    .expect("instructions")
}

fn editor(content: &str) -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = wired(feed_app());
    app.open_feed();
    let _ = drain(&rx);
    app.update(AppEvent::FeedInstructions(Ok(view(content))));
    app.update(AppEvent::Brief(Ok(brief_value())));
    press(&mut app, KeyCode::Char('e'));
    assert!(matches!(app.overlay, Overlay::FeedEditor { .. }));
    (app, rx)
}

fn restores(rx: &std::sync::mpsc::Receiver<WorkerCommand>) -> usize {
    drain(rx)
        .iter()
        .filter(|c| matches!(c, WorkerCommand::RestoreFeedInstructions { .. }))
        .count()
}

#[test]
fn esc_with_nothing_changed_closes_at_once() {
    let (mut app, _rx) = editor("Design jobs near me");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
}

#[test]
fn esc_with_unsaved_edits_asks_before_throwing_them_away() {
    let (mut app, _rx) = editor("Design jobs near me");
    type_text(&mut app, " and coffee");
    press(&mut app, KeyCode::Esc);
    assert!(
        matches!(app.overlay, Overlay::FeedEditor { .. }),
        "closed with unsaved edits"
    );
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("unsaved"), "{frame}");
    assert!(
        frame.contains("Design jobs near me and coffee"),
        "the edits are still there: {frame}"
    );
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None, "a second Esc discards");
}

#[test]
fn any_other_key_withdraws_the_discard_question() {
    let (mut app, _rx) = editor("Design jobs near me");
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "y");
    press(&mut app, KeyCode::Esc);
    assert!(
        matches!(app.overlay, Overlay::FeedEditor { .. }),
        "the question is asked again, because the person kept typing"
    );
}

#[test]
fn restoring_over_unsaved_edits_asks_first() {
    let (mut app, rx) = editor("Design jobs near me");
    type_text(&mut app, " and coffee");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('r'));
    assert_eq!(restores(&rx), 0, "the first r only asks");
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("replace your unsaved edits"), "{frame}");
    press(&mut app, KeyCode::Char('r'));
    assert_eq!(restores(&rx), 1, "the second r restores");
}

#[test]
fn restoring_with_nothing_unsaved_does_not_ask() {
    let (mut app, rx) = editor("Design jobs near me");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('r'));
    assert_eq!(restores(&rx), 1);
}

#[test]
fn the_cursor_is_drawn_and_a_long_line_scrolls_to_follow_it() {
    let long = format!("{} TAIL-MARKER", "word ".repeat(60));
    let (mut app, _rx) = editor(&long);
    // The editor opens with the cursor at the end of the text.
    let buffer = ui::render(&app, 120, 40);
    let frame = text(&buffer);
    assert!(
        frame.contains("TAIL-MARKER"),
        "the end of a long line is reachable: {frame}"
    );
    let mut caret = 0;
    for y in 0..40 {
        for x in 0..120 {
            if buffer
                .get(x, y)
                .is_some_and(|cell| cell.style.bg == Role::Primary)
            {
                caret += 1;
            }
        }
    }
    assert_eq!(caret, 1, "exactly one cell marks the cursor");
    type_text(&mut app, "!");
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("TAIL-MARKER!"), "{frame}");
}
