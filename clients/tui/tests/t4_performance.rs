mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::cell::{CellBuffer, render_diff_mode};
use hutch_tui::events::AppEvent;
use hutch_tui::model::{RunDetail, RunSummary};
use hutch_tui::ui;
use hutch_tui::work::motion::DensityPreference;
use serde_json::json;
use support::t3::*;
use support::*;

fn working_app() -> App {
    let mut app = t3_app();
    app.set_viewport(120, 40);
    app.screen = Screen::Chat;
    app.focus = Focus::Stream;
    app.chat_prompt = "Stream a reply".into();
    app.current_run = Some(RunSummary {
        id: "run-working".into(),
        bot_id: "default".into(),
        state: "running".into(),
        terminal: false,
        prompt: "Stream a reply".into(),
        created_at: "2026-12-15T12:00:00.000Z".into(),
        started_at: Some("2026-12-15T12:00:00.000Z".into()),
        ..RunSummary::default()
    });
    app.runs = vec![app.current_run.clone().expect("run")];
    app.records = vec![json!({
        "record_kind": "unmapped",
        "run_seq": 1,
        "store_seq": 1,
        "raw": {"params": {"update": {
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "streamed text"}
        }}}
    })];
    app
}

fn approval_at(run_id: &str) -> hutch_tui::work::approval::ApprovalView {
    approval(
        "a-attention",
        run_id,
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-attention",
    )
}

fn row_has_bold(buffer: &CellBuffer, needle: &str) -> bool {
    for (row, line) in buffer.lines().iter().enumerate() {
        if let Some(col) = line.find(needle)
            && let Some(cell) = buffer.get(col, row)
        {
            return cell.style.bold;
        }
    }
    false
}

#[test]
fn default_motion_pulses_presence_blinks_cursor_and_pulses_approval_twice() {
    let mut app = working_app();
    for (time, glyph) in [(0, '●'), (120, '◐'), (240, '◑'), (360, '◒'), (480, '●')] {
        app.set_motion_time(time);
        let buffer = ui::render(&app, 120, 40);
        let status = buffer.lines()[0].clone();
        assert!(
            status.contains(&format!("{glyph} working")),
            "time {time}: {status}"
        );
        let sidebar = buffer
            .lines()
            .iter()
            .skip(1)
            .find(|line| line.contains("Hutch") && line.contains("working"))
            .cloned()
            .unwrap_or_default();
        assert!(sidebar.contains(glyph), "sidebar at {time}: {sidebar}");
    }

    for (time, expected) in [(0, true), (530, false), (1060, true)] {
        app.set_motion_time(time);
        let frame = text(&ui::render(&app, 120, 40));
        assert_eq!(
            frame.contains('\u{258c}'),
            expected,
            "cursor at {time}: {frame}"
        );
    }
}

fn approval_attention_app() -> App {
    let mut app = t3_app();
    app.set_viewport(120, 40);
    app.screen = Screen::Chat;
    let run = run_summary("run-wait", "completed", true, "Wait");
    app.current_run = Some(run.clone());
    app.chat_prompt = "Wait".into();
    app.work.details.insert(
        "run-wait".into(),
        RunDetail {
            run,
            ..Default::default()
        },
    );
    app.update(AppEvent::Approvals(Ok(vec![approval_at("run-wait")])));
    app
}

#[test]
fn default_approval_attention_pulses_twice_then_rests() {
    let mut app = approval_attention_app();
    assert!(app.approval_pulse("a-attention"));
    assert!(row_has_bold(&ui::render(&app, 120, 40), "WAITING ON YOU"));
    app.set_motion_time(200);
    assert!(!app.approval_pulse("a-attention"));
    assert!(!row_has_bold(&ui::render(&app, 120, 40), "WAITING ON YOU"));
    app.set_motion_time(400);
    assert!(app.approval_pulse("a-attention"));
    app.set_motion_time(600);
    assert!(!app.approval_pulse("a-attention"));
    app.set_motion_time(800);
    assert!(!app.approval_pulse("a-attention"));
    assert!(
        app.next_redraw_deadline_ms().is_none(),
        "attention never loops and no other motion is active"
    );
}

#[test]
fn reduced_motion_stills_all_three_interactions_and_is_respected_first() {
    let mut app = working_app();
    app.set_reduced_motion(true);
    app.set_motion_time(120);
    let reduced = ui::render(&app, 120, 40);
    let reduced_text = text(&reduced);
    assert!(reduced_text.contains("● working"), "{reduced_text}");
    assert!(!reduced_text.contains("◐"), "{reduced_text}");
    app.set_motion_time(530);
    let steady = text(&ui::render(&app, 120, 40));
    assert!(steady.contains('\u{258c}'), "steady cursor: {steady}");
    assert!(app.next_redraw_deadline_ms().is_none());

    let mut approval_app = t3_app();
    approval_app.set_viewport(120, 40);
    approval_app.screen = Screen::Chat;
    approval_app.current_run = Some(run_summary("run-wait", "completed", true, "Wait"));
    approval_app.chat_prompt = "Wait".into();
    approval_app.set_reduced_motion(true);
    approval_app.set_motion_time(0);
    approval_app.update(AppEvent::Approvals(Ok(vec![approval_at("run-wait")])));
    assert!(approval_app.approval_attention.is_empty());
    assert!(!approval_app.approval_pulse("a-attention"));
    let frame = text(&ui::render(&approval_app, 120, 40));
    assert!(frame.contains('\u{29d7}'), "{frame}");
    assert!(frame.contains("WAITING ON YOU"), "{frame}");

    app.performance_mode = true;
    assert!(
        !app.motion_active(),
        "performance mode never overrides reduced"
    );
}

#[test]
fn screen_reader_mode_stills_decorative_motion_and_keeps_state_words() {
    let mut app = working_app();
    app.screen_reader_mode = true;
    app.set_motion_time(120);
    assert!(!app.motion_active());
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("● working"), "{frame}");
    assert!(!frame.contains("◐"), "{frame}");
    assert!(app.next_redraw_deadline_ms().is_none());
    app.set_motion_time(530);
    assert!(
        text(&ui::render(&app, 120, 40)).contains('▌'),
        "cursor stays steady"
    );
}

#[test]
fn performance_mode_palette_settings_and_persistence() {
    let mut app = t3_app();
    app.screen = Screen::Chat;
    let app_data = app.app_data.clone();
    let (mut app, _rx) = wired(app);
    press_mod(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    type_text(&mut app, "Performance mode");
    press(&mut app, KeyCode::Enter);
    assert!(app.performance_mode);
    assert_eq!(app.notice.as_deref(), Some("Performance mode: on"));
    let saved = std::fs::read_to_string(app_data.join("desktop/tui-preferences.json"))
        .expect("preferences saved");
    assert!(saved.contains("\"performance_mode\": true"), "{saved}");
    let mut reloaded = t3_app();
    reloaded.app_data = app_data.clone();
    reloaded.load_performance_mode_preference();
    assert!(reloaded.performance_mode);

    app.open_settings();
    app.work.settings_selected = 7;
    // Settings scrolls to keep the selected row on screen. The data-location
    // row wraps with the length of the temp path, so a 40-row frame fits the
    // next row on one machine and not on another. Render tall enough that the
    // assertion does not depend on where the test data lives.
    let settings = text(&ui::render(&app, 120, 80));
    assert!(settings.contains("MOTION"), "{settings}");
    assert!(settings.contains("Performance mode"), "{settings}");
    assert!(settings.contains("Reduced motion (system)"), "{settings}");
    press(&mut app, KeyCode::Enter);
    assert!(!app.performance_mode);
    assert_eq!(app.notice.as_deref(), Some("Performance mode: off"));

    app.work.settings_selected = 9;
    press(&mut app, KeyCode::Enter);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("desktop-shared motion has no desktop or daemon store"),
        "{:?}",
        app.notice
    );
    app.work.settings_selected = 10;
    press(&mut app, KeyCode::Enter);
    assert!(
        app.notice.as_deref().unwrap_or("").contains("Density:"),
        "{:?}",
        app.notice
    );
}

#[test]
fn performance_mode_density_composes_and_restores_prior_density() {
    let mut app = t3_app();
    app.set_viewport(120, 40);
    assert!(!app.compact_density());
    app.density = DensityPreference::Full;
    app.set_performance_mode(true, false);
    assert!(
        app.compact_density(),
        "performance turns compact density on"
    );
    app.set_performance_mode(false, false);
    assert!(!app.compact_density(), "prior full density restored");
    app.density = DensityPreference::Compact;
    app.set_performance_mode(true, false);
    assert!(app.compact_density());
    app.set_performance_mode(false, false);
    assert!(app.compact_density(), "prior compact density restored");
    app.density = DensityPreference::Auto;
    app.set_viewport(80, 24);
    assert!(app.compact_density(), "compact width auto density");
}

#[test]
fn performance_mode_emits_no_pulse_frames_and_streams_in_chunks() {
    let mut app = working_app();
    app.set_performance_mode(true, false);
    app.set_motion_time(0);
    let first = ui::render(&app, 120, 40);
    let first_text = text(&first);
    assert!(first_text.contains("● working"), "{first_text}");
    app.set_motion_time(240);
    let second = ui::render(&app, 120, 40);
    assert_eq!(first_text, text(&second), "pulse frames must be stilled");
    let mut previous = first.clone();
    let mut out = Vec::new();
    render_diff_mode(&mut previous, &second, &mut out, app.theme(), true, false).expect("diff");
    assert!(
        out.is_empty(),
        "sidebar and frame redraw nothing on a motion tick"
    );
    assert!(app.next_redraw_deadline_ms().is_none());

    let mut stream_app = working_app();
    stream_app.set_performance_mode(true, false);
    stream_app.records.clear();
    stream_app.dirty = false;
    let chunk = |seq: u64, text: &str| {
        json!({
            "record_kind": "unmapped",
            "run_id": "run-working",
            "run_seq": seq,
            "store_seq": seq,
            "raw": {"params": {"update": {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text}
            }}}
        })
    };
    stream_app.update(AppEvent::SseRecord(chunk(1, "one ")));
    stream_app.update(AppEvent::SseRecord(chunk(2, "two")));
    assert!(stream_app.records.is_empty(), "tokens wait for a chunk");
    assert!(!stream_app.dirty);
    stream_app.set_motion_time(100);
    stream_app.tick_motion(100);
    assert!(stream_app.records.is_empty(), "chunk interval not reached");
    stream_app.set_motion_time(120);
    stream_app.tick_motion(120);
    assert_eq!(stream_app.records.len(), 2, "chunk flushed as one batch");
    assert!(stream_app.dirty);
    let frame = text(&ui::render(&stream_app, 120, 40));
    assert!(frame.contains("one two"), "{frame}");
    stream_app.dirty = false;
    stream_app.update(AppEvent::SseRecord(chunk(3, " three")));
    assert_eq!(
        stream_app.records.len(),
        2,
        "next token held in the next chunk"
    );
    stream_app.set_motion_time(240);
    stream_app.tick_motion(240);
    assert_eq!(stream_app.records.len(), 3);
}

fn history_app() -> App {
    let mut app = t3_app();
    app.set_viewport(120, 40);
    app.screen = Screen::History;
    app.sidebar_visible = false;
    let mut runs = Vec::new();
    let mut details = Vec::new();
    for index in 1..=12 {
        let id = format!("run-chat-{index}");
        let prompt = format!("chat number {index:02}");
        let mut run = run_summary(&id, "completed", true, &prompt);
        run.bot_id = "research".into();
        run.created_at = format!("2026-12-15T12:{index:02}:00.000Z");
        let summary = run.clone();
        runs.push(run);
        details.push((
            id,
            RunDetail {
                run: summary,
                ..Default::default()
            },
        ));
    }
    app.runs = runs;
    for (id, detail) in details {
        app.work.details.insert(id, detail);
    }
    app
}

#[test]
fn performance_mode_pages_history_instead_of_drawing_every_page() {
    let mut app = history_app();
    assert_eq!(app.history_chats().len(), 12);
    app.performance_mode = true;
    app.work.history_selected = 0;
    let first = text(&ui::render(&app, 120, 40));
    assert!(first.contains("page 1/2"), "{first}");
    assert!(first.contains("older pages in"), "{first}");
    assert!(first.contains("chat number 01"), "{first}");
    assert!(!first.contains("chat number 12"), "{first}");
    app.work.history_selected = 11;
    let second = text(&ui::render(&app, 120, 40));
    assert!(second.contains("page 2/2"), "{second}");
    assert!(second.contains("chat number 12"), "{second}");
    assert!(!second.contains("chat number 01"), "{second}");
}
