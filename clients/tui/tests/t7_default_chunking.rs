// Temporary probe file retained as a small regression check for default coalescing.
mod support;

use hutch_tui::app::Screen;
use hutch_tui::events::AppEvent;
use hutch_tui::model::RunSummary;
use serde_json::json;
use support::*;

#[test]
fn default_mode_holds_stream_text_until_the_chunk_deadline() {
    let mut app = base_app();
    app.screen = Screen::Chat;
    app.current_run = Some(RunSummary {
        id: "run-default".into(),
        state: "running".into(),
        prompt: "held".into(),
        created_at: "2026-12-15T12:00:00.000Z".into(),
        ..RunSummary::default()
    });
    app.chat_prompt = "held".into();
    app.update(AppEvent::SseRecord(json!({
        "record_kind": "unmapped",
        "run_seq": 1,
        "store_seq": 1,
        "raw": {"params": {"update": {
            "sessionUpdate": "agent_message_chunk",
            "content": {"text": "held"}
        }}}
    })));
    assert!(app.records.is_empty());
    app.set_motion_time(120);
    app.tick_motion(120);
    assert_eq!(app.records.len(), 1);
}
