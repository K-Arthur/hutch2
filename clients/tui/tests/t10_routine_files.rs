//! Routine files from `/v1/routines` on the Routines screen: shown beside
//! the assistants' own schedules, turned on or off with space, and run once
//! with `r`, each through the daemon's own routes.
mod support;

use crossterm::event::KeyCode;
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::Problem;
use hutch_tui::work::parse_rfc3339_secs;
use hutch_tui::work::routines::RoutineFile;
use serde_json::json;
use support::t3::{press, wired};
use support::t5::*;

fn weekly_report(enabled: bool) -> RoutineFile {
    serde_json::from_value(json!({
        "id": "weekly-report",
        "name": "Weekly report",
        "agent": "alpha",
        "enabled": enabled,
        "schedule": {"kind": "every", "seconds": 3600, "starts_at": "2026-12-16T12:00:00Z"},
        "source": "routine",
        "editable": true,
        "next_fire_at": if enabled { json!("2026-12-16T14:00:00Z") } else { json!(null) },
        "last_firing": {
            "firing": "f-1", "scheduled_for": "2026-12-16T12:00:00Z", "manual": false,
            "run_status": "fired", "completion_status": "succeeded",
            "attempts": [{"attempt": 1, "record": "routine fired", "run_id": "run-weekly"}]
        }
    }))
    .expect("routine file")
}

fn assistant_schedule() -> RoutineFile {
    serde_json::from_value(json!({
        "id": "assistant:alpha", "name": "Mail", "agent": "alpha", "enabled": true,
        "schedule": {"kind": "cron", "expression": "0 7 * * *", "timezone": "America/Vancouver"},
        "source": "assistant", "editable": false
    }))
    .expect("assistant schedule")
}

fn screen_text(app: &hutch_tui::app::App) -> String {
    assert_frame_size(app, 120, 40)
}

fn opened(
    enabled: bool,
) -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let mut app = t5_app("routine-files");
    app.bots.push(routine_bot());
    app.update(AppEvent::RoutineFiles(Ok(vec![
        weekly_report(enabled),
        assistant_schedule(),
    ])));
    let (mut app, rx) = wired(app);
    app.open_routines_at(parse_rfc3339_secs("2026-12-16T13:00:00Z").expect("clock"));
    while rx.try_recv().is_ok() {}
    let index = app
        .work
        .routines
        .iter()
        .position(|row| row.id == "routine:weekly-report")
        .expect("routine row");
    app.work.routines_selected = index;
    (app, rx)
}

#[test]
fn a_routine_file_shows_its_schedule_next_time_and_last_firing() {
    let (app, _rx) = opened(true);
    let text = screen_text(&app);
    for needle in [
        "Weekly report",
        "routine",
        "every 1h · from 2026-12-16T12:00:00Z",
        "next: 2026-12-16T14:00:00Z",
        "last: fired · succeeded · attempt 1 · run run-weekly",
        "state: on · space turns this routine off · r runs it once now",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in\n{text}");
    }
    let rows = app
        .work
        .routines
        .iter()
        .filter(|row| row.bot_id == "alpha")
        .count();
    assert_eq!(rows, 3, "the assistant's own cron shows once, not twice");
}

#[test]
fn f_cycles_the_waiting_for_you_filter_and_counts_from_all_rows() {
    let mut app = t5_app("routine-files-filter");
    app.bots.push(routine_bot());
    let mut waiting = weekly_report(true);
    waiting.id = "restock".into();
    waiting.name = "Restock check".into();
    waiting.last_firing = Some(json!({
        "firing": "f-wait", "scheduled_for": "2026-12-16T12:00:00Z", "manual": false,
        "run_status": "fired", "completion_status": "pending", "waiting_for_you": true,
        "attempts": [{"attempt": 1, "record": "routine fired", "run_id": "run-wait"}]
    }));
    let mut failed = weekly_report(true);
    failed.id = "digest".into();
    failed.name = "Grant calls digest".into();
    failed.last_firing = Some(json!({
        "firing": "f-fail", "scheduled_for": "2026-12-16T12:00:00Z", "manual": false,
        "run_status": "failed", "completion_status": "failed",
        "attempts": [{"attempt": 1, "record": "routine finished", "run_id": "run-fail"}]
    }));
    let mut paused = weekly_report(false);
    paused.id = "invoice".into();
    paused.name = "Invoice follow-ups".into();
    app.update(AppEvent::RoutineFiles(Ok(vec![
        weekly_report(true),
        waiting,
        failed,
        paused,
    ])));
    let (mut app, _rx) = wired(app);
    app.open_routines_at(parse_rfc3339_secs("2026-12-16T13:00:00Z").expect("clock"));
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('f'));
    }
    assert_eq!(app.work.routines_filter.label(), "NEEDS YOU");
    assert_eq!(app.work.routines.len(), 1);
    assert_eq!(app.work.routines[0].title, "Restock check");
    let text = screen_text(&app);
    assert!(text.contains("NEEDS YOU"), "{text}");
    assert!(text.contains("f filter · on "), "{text}");
    assert!(text.contains("needs you 1"), "{text}");
    assert!(text.contains("1 shown"), "{text}");
    assert!(text.contains("waiting for you"), "{text}");
    press(&mut app, KeyCode::Char('f'));
    assert_eq!(app.work.routines_filter.label(), "PAUSED");
    assert_eq!(app.work.routines.len(), 1);
    assert_eq!(app.work.routines[0].title, "Invoice follow-ups");
}

#[test]
fn history_shows_each_step_and_alert_delivery() {
    let lines = hutch_tui::work::routines::history_lines(&json!([
        {"firing": "f-3", "scheduled_for": "2026-12-16T13:00:00Z", "manual": false,
         "run_status": "failed", "completion_status": "failed", "trigger_kind": "schedule",
         "steps": [
             {"index": 0, "kind": "agent_turn", "label": "Ask", "status": "done", "run_id": "run-step-1"},
             {"index": 1, "kind": "condition", "label": "Only if the page text changed", "status": "failed", "code": "page_unavailable"},
             {"index": 2, "kind": "notify", "label": "Notify", "status": "queued"}
         ],
         "deliveries": [{"kind": "alert", "target": "feed", "status": "delivered"}],
         "attempts": [{"attempt": 1, "record": "routine finished", "run_id": "run-1", "side_effects_possible": false}]}
    ]));
    let text = lines.join("\n");
    for needle in [
        "step 1 · Ask · done · run run-step-1",
        "step 2 · Only if the page text changed · failed · page_unavailable",
        "step 3 · Notify · queued",
        "delivery · alert · feed · delivered",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in\n{text}");
    }
}

#[test]
fn space_turns_a_routine_off_through_the_daemon() {
    let (mut app, rx) = opened(true);
    press(&mut app, KeyCode::Char(' '));
    match rx.try_recv().expect("a command") {
        WorkerCommand::SetRoutineEnabled { id, enabled, key } => {
            assert_eq!(id, "weekly-report");
            assert!(!enabled);
            assert!(key.starts_with("hutch-tui-routine-enabled-weekly-report-"));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn r_runs_a_routine_once_and_r_on_an_assistant_schedule_does_nothing() {
    let (mut app, rx) = opened(false);
    press(&mut app, KeyCode::Char('r'));
    match rx.try_recv().expect("a command") {
        WorkerCommand::RunRoutineNow { id, key } => {
            assert_eq!(id, "weekly-report");
            assert!(key.starts_with("hutch-tui-routine-run-weekly-report-"));
        }
        other => panic!("unexpected {other:?}"),
    }
    app.work.routines_selected = 0;
    press(&mut app, KeyCode::Char('r'));
    assert!(
        rx.try_recv().is_err(),
        "no run for an assistant's own schedule"
    );
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|text| text.contains("runs on the assistant's schedule")),
        "{:?}",
        app.notice
    );
}

#[test]
fn a_refused_change_says_so_and_keeps_the_last_known_state() {
    let (mut app, _rx) = opened(true);
    app.update(AppEvent::RoutineChanged {
        id: "weekly-report".into(),
        verb: "turn off".into(),
        result: Err(Problem::new(
            409,
            "not_editable",
            "assistant schedules are read-only",
        )),
    });
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|text| text.contains("could not turn off weekly-report")),
        "{:?}",
        app.notice
    );
    let row = app
        .work
        .routines
        .iter()
        .find(|row| row.id == "routine:weekly-report")
        .expect("row");
    assert!(!row.paused);
}

#[test]
fn a_firing_waiting_on_a_retry_reads_as_pending_not_as_never_run() {
    let mut app = t5_app("routine-files-retry");
    app.bots.push(routine_bot());
    let mut file = weekly_report(true);
    file.last_firing = Some(json!({
        "firing": "f-2", "scheduled_for": "2026-12-16T12:00:00Z", "manual": true,
        "run_status": "retrying", "completion_status": "pending",
        "retry_at": "2026-12-16T12:02:00Z",
        "attempts": [{"attempt": 1, "record": "routine finished", "run_id": "run-a"}]
    }));
    app.update(AppEvent::RoutineFiles(Ok(vec![file])));
    app.open_routines_at(parse_rfc3339_secs("2026-12-16T12:01:00Z").expect("clock"));
    let text = screen_text(&app);
    assert!(
        text.contains("Weekly report · Mail · routine · pending"),
        "{text}"
    );
    assert!(text.contains("retry at"), "{text}");
    assert!(!text.contains("routine · not run yet"), "{text}");
}

#[test]
fn h_asks_for_a_routines_history_and_shows_each_firing_and_attempt() {
    let (mut app, rx) = opened(true);
    press(&mut app, KeyCode::Char('h'));
    match rx.try_recv().expect("a command") {
        WorkerCommand::FetchRoutineHistory { id } => assert_eq!(id, "weekly-report"),
        other => panic!("unexpected {other:?}"),
    }
    app.update(AppEvent::RoutineHistory {
        id: "weekly-report".into(),
        result: Ok(json!([
            {"firing": "f-2", "scheduled_for": "2026-12-16T13:00:00Z", "manual": true,
             "run_status": "retrying", "completion_status": "pending", "skip_reason": null,
             "retry_at": "2026-12-16T13:02:00Z",
             "attempts": [{"attempt": 1, "record": "routine fired", "status": "fired", "run_id": "run-b"},
                          {"attempt": 1, "record": "routine finished", "status": "finished",
                           "run_id": "run-b", "run_state": "failed", "side_effects_possible": false}]},
            {"firing": "f-1", "scheduled_for": "2026-12-16T12:00:00Z", "manual": false,
             "run_status": "skipped", "completion_status": "none", "skip_reason": "agent_busy",
             "retry_at": null, "attempts": []}
        ])),
    });
    let text = screen_text(&app);
    for needle in [
        "History · Weekly report",
        "2026-12-16T13:00:00Z · run now · retrying · pending · retry at 2026-12-16T13:02:00Z",
        "attempt 1 · finished · run run-b · failed · no side effects possible",
        "2026-12-16T12:00:00Z · scheduled · skipped · none · agent_busy",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in\n{text}");
    }
    assert!(
        !text.contains("attempt 1 · fired"),
        "one line per attempt:\n{text}"
    );
}

#[test]
fn h_on_an_assistants_own_row_sends_nothing() {
    let (mut app, rx) = opened(true);
    app.work.routines_selected = 0;
    press(&mut app, KeyCode::Char('h'));
    assert!(rx.try_recv().is_err());
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|text| text.contains("enter opens")),
        "{:?}",
        app.notice
    );
}
