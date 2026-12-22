mod support;

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::events::{AppEvent, InputEvent};
use hutch_tui::model::RunDetail;
use hutch_tui::ui;
use serde_json::{Value, json};
use support::*;

fn run_app(state: &str, terminal: bool) -> App {
    let mut app = base_app();
    app.set_viewport(120, 40);
    app.screen = Screen::Chat;
    app.focus = Focus::Composer;
    let run = run_summary("run-syn", state, terminal, "Synthetic run");
    app.chat_prompt = run.prompt.clone();
    app.current_run = Some(run.clone());
    app.runs = vec![run];
    app
}

fn chunk(seq: u64, text: &str) -> Value {
    json!({
        "record_kind": "unmapped",
        "run_id": "run-syn",
        "run_seq": seq,
        "store_seq": seq,
        "occurred_at": "2026-12-15T12:00:01.000Z",
        "raw": {"params": {"update": {
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}
        }}}
    })
}

fn tool_pair(seq: u64, index: u64) -> Vec<Value> {
    vec![
        json!({"type": "tool.proposed", "run_seq": seq, "store_seq": seq,
            "occurred_at": "2026-12-15T12:00:02.000Z",
            "payload": {"tool_call_id": format!("t{index}"), "tool_name": "file.read",
                "raw_input": {"path": format!("f{index}.txt")}}}),
        json!({"type": "tool.executed", "run_seq": seq + 1, "store_seq": seq + 1,
            "occurred_at": "2026-12-15T12:00:03.000Z",
            "payload": {"tool_call_id": format!("t{index}"), "tool_name": "file.read",
                "result": {"output": format!("output {index}\nsecond line")},
                "receipt": {"tool_call_id": format!("t{index}"), "kind": "execution",
                    "outcome": "executed", "output": format!("output {index}\nsecond line")}}}),
    ]
}

fn tool_history(tools: usize) -> Vec<Value> {
    let mut records = Vec::new();
    let mut seq = 1;
    for index in 0..tools as u64 {
        records.extend(tool_pair(seq, index));
        seq += 2;
    }
    records
}

fn chunk_history(chunks: usize) -> Vec<Value> {
    (1..=chunks as u64)
        .map(|seq| chunk(seq, "streamed token "))
        .collect()
}

fn fastest(iters: usize, mut op: impl FnMut()) -> u64 {
    let mut best = u64::MAX;
    for _ in 0..iters {
        let start = Instant::now();
        op();
        best = best.min(start.elapsed().as_nanos() as u64);
    }
    best
}

fn assert_flat(label: &str, small: u64, large: u64) {
    let limit = small.saturating_mul(4).saturating_add(200_000);
    assert!(
        large <= limit,
        "{label} grew with history: small={small}ns large={large}ns limit={limit}ns"
    );
}

fn chunk_frame(app: &mut App, seq: u64) {
    app.update(AppEvent::SseRecord(chunk(seq, "extra ")));
    let now = app.motion_time_ms.saturating_add(120);
    app.set_motion_time(now);
    app.tick_motion(now);
    let _ = ui::render(app, 120, 40);
}

fn key_frame(app: &mut App) {
    app.handle_input(InputEvent::Key(KeyEvent::new(
        KeyCode::Char('a'),
        KeyModifiers::NONE,
    )));
    let _ = ui::render(app, 120, 40);
}

fn history_app(runs: usize) -> App {
    let mut app = base_app();
    app.set_viewport(120, 40);
    app.screen = Screen::History;
    app.sidebar_visible = false;
    let mut list = Vec::new();
    let mut details = Vec::new();
    for index in 1..=runs {
        let id = format!("run-chat-{index}");
        let prompt = format!("chat number {index:03}");
        let mut run = run_summary(&id, "completed", true, &prompt);
        run.bot_id = "research".into();
        run.created_at = format!("2026-12-15T12:{:02}:00.000Z", index % 60);
        let summary = run.clone();
        list.push(run);
        details.push((
            id,
            RunDetail {
                run: summary,
                ..Default::default()
            },
        ));
    }
    app.runs = list;
    for (id, detail) in details {
        app.work.details.insert(id, detail);
    }
    app
}

#[test]
fn frame_cost_stays_flat_as_history_grows_for_chunks_keys_and_scroll() {
    for (kind, small_history, large_history) in [
        ("chunks", chunk_history(400), chunk_history(4000)),
        ("tools", tool_history(200), tool_history(2000)),
    ] {
        let mut small = run_app("running", false);
        small.records = small_history;
        let _ = ui::render(&small, 120, 40);
        let small_chunk = fastest(6, || chunk_frame(&mut small, 10_000));
        let small_key = fastest(6, || key_frame(&mut small));

        let mut large = run_app("running", false);
        large.records = large_history;
        let _ = ui::render(&large, 120, 40);
        let large_chunk = fastest(6, || chunk_frame(&mut large, 20_000));
        let large_key = fastest(6, || key_frame(&mut large));

        assert_flat(
            &format!("{kind} streamed chunk frame"),
            small_chunk,
            large_chunk,
        );
        assert_flat(&format!("{kind} keystroke frame"), small_key, large_key);
    }

    let mut small_scroll = run_app("running", false);
    small_scroll.records = tool_history(200);
    small_scroll.focus = Focus::Stream;
    small_scroll.stream_focus = Some(5);
    let _ = ui::render(&small_scroll, 120, 40);
    let small_scroll_ns = fastest(6, || {
        small_scroll.handle_input(InputEvent::Key(KeyEvent::new(
            KeyCode::Char('j'),
            KeyModifiers::NONE,
        )));
        let _ = ui::render(&small_scroll, 120, 40);
    });

    let mut large_scroll = run_app("running", false);
    large_scroll.records = tool_history(2000);
    large_scroll.focus = Focus::Stream;
    large_scroll.stream_focus = Some(5);
    let _ = ui::render(&large_scroll, 120, 40);
    let large_scroll_ns = fastest(6, || {
        large_scroll.handle_input(InputEvent::Key(KeyEvent::new(
            KeyCode::Char('j'),
            KeyModifiers::NONE,
        )));
        let _ = ui::render(&large_scroll, 120, 40);
    });
    assert_flat("scroll keystroke frame", small_scroll_ns, large_scroll_ns);
}

#[test]
fn burst_stream_coalesces_by_default_and_renders_bounded_by_screen() {
    let mut burst = run_app("running", false);
    burst.dirty = false;
    for seq in 1..=1500 {
        burst.update(AppEvent::SseRecord(chunk(seq, "burst ")));
    }
    assert!(
        burst.records.is_empty(),
        "default mode must hold streamed chunks until the frame budget"
    );
    assert!(!burst.dirty, "coalesced burst marked the screen dirty");
    assert_eq!(burst.deferred_stream.len(), 1500);
    burst.set_motion_time(120);
    burst.tick_motion(120);
    assert_eq!(burst.records.len(), 1500, "chunk flushed as one batch");
    assert!(burst.dirty);
    let frame = ui::render(&burst, 120, 40);
    assert_eq!(frame.lines().len(), 40);

    let mut small = run_app("running", false);
    small.records = tool_history(200);
    let _ = ui::render(&small, 120, 40);
    let small_render = fastest(6, || {
        let _ = ui::render(&small, 120, 40);
    });
    let mut large = run_app("running", false);
    large.records = tool_history(2000);
    let _ = ui::render(&large, 120, 40);
    let large_render = fastest(6, || {
        let _ = ui::render(&large, 120, 40);
    });
    assert_flat("burst history render", small_render, large_render);
}

#[test]
fn per_record_cost_late_in_a_long_run_matches_early() {
    let mut app = run_app("running", false);
    app.records = tool_history(2000);
    let _ = ui::render(&app, 120, 40);
    let base = app.records.len() as u64 + 100;
    let mut early = 0u64;
    let mut late = 0u64;
    for step in 0..120u64 {
        let started = Instant::now();
        chunk_frame(&mut app, base + step);
        let elapsed = started.elapsed().as_nanos() as u64;
        if step == 20 {
            early = elapsed;
        }
        if step == 110 {
            late = elapsed;
        }
    }
    assert_flat("late per-record update+render", early, late);
}

fn parked_app(records_input: Vec<Value>) -> App {
    let mut records = records_input;
    let seq = records.len() as u64 + 1;
    let parked = approval(
        "a-park",
        "run-syn",
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-1",
    );
    records.push(json!({
        "type": "approval.requested",
        "run_seq": seq,
        "store_seq": seq,
        "occurred_at": "2026-12-15T12:00:04.000Z",
        "payload": {"approval_id": parked.id, "requested_at": parked.requested_at,
            "expires_at": parked.expires_at}
    }));
    let mut app = run_app("waiting_approval", false);
    app.records = records.clone();
    app.work.approvals = vec![parked];
    app.work.details.insert(
        "run-syn".into(),
        RunDetail {
            run: app.current_run.clone().expect("run"),
            events: records,
            ..Default::default()
        },
    );
    app.focus = Focus::Stream;
    let index = app
        .timeline()
        .iter()
        .position(|item| matches!(&item.kind, hutch_tui::transcript::ItemKind::Approval(_)))
        .expect("approval item");
    app.stream_focus = Some(index);
    let _ = ui::render(&app, 120, 40);
    app.dirty = false;
    app
}

fn parked_second(records: Vec<Value>) -> (u64, std::time::Duration) {
    let mut app = parked_app(records);
    let start = Instant::now();
    let mut renders = 0u64;
    let mut now = 0u64;
    while now < 1000 {
        let Some(deadline) = app.next_redraw_deadline_ms() else {
            break;
        };
        if deadline > 1000 {
            break;
        }
        now = deadline;
        app.tick_motion(now);
        if app.dirty {
            let _ = ui::render(&app, 120, 40);
            app.dirty = false;
            renders += 1;
        }
    }
    (renders, start.elapsed())
}

#[test]
fn parked_run_motion_second_does_near_zero_work_and_no_rebuild() {
    for records in [tool_history(100), tool_history(1000)] {
        let (renders, elapsed) = parked_second(records);
        assert!(
            renders <= 2,
            "parked motion rendered {renders} frames in one second"
        );
        assert!(
            elapsed.as_millis() < 500,
            "parked motion second took too long"
        );
    }
}

#[test]
fn history_screen_renders_flat_with_many_saved_chats() {
    let mut small = history_app(60);
    let _ = ui::render(&small, 120, 40);
    let small_render = fastest(6, || {
        let _ = ui::render(&small, 120, 40);
    });
    let small_key = fastest(6, || {
        small.handle_input(InputEvent::Key(KeyEvent::new(
            KeyCode::Char('j'),
            KeyModifiers::NONE,
        )));
        let _ = ui::render(&small, 120, 40);
    });

    let mut large = history_app(600);
    let _ = ui::render(&large, 120, 40);
    let large_render = fastest(6, || {
        let _ = ui::render(&large, 120, 40);
    });
    let large_key = fastest(6, || {
        large.handle_input(InputEvent::Key(KeyEvent::new(
            KeyCode::Char('j'),
            KeyModifiers::NONE,
        )));
        let _ = ui::render(&large, 120, 40);
    });
    assert_flat("history frame", small_render, large_render);
    assert_flat("history keystroke frame", small_key, large_key);
}
