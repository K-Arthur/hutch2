//! The routine editor on the Routines screen: `n` makes a routine, `e`
//! edits a routine file, ctrl+o previews the next times, ctrl+s saves. A new
//! routine is saved off; the daemon checks every field.
mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::Problem;
use hutch_tui::work::Overlay;
use hutch_tui::work::parse_rfc3339_secs;
use hutch_tui::work::routines::RoutineFile;
use serde_json::{Value, json};
use support::t3::{press, press_mod, wired};
use support::t5::*;

fn weekly() -> RoutineFile {
    RoutineFile::from_value(json!({
        "schema_version": "1.0.0",
        "id": "weekly-report", "name": "Weekly report", "agent": "alpha", "enabled": true,
        "schedule": {"kind": "every", "seconds": 3600, "starts_at": "2026-12-16T12:00:00Z"},
        "stagger_seconds": 30,
        "steps": [{"kind": "agent_turn", "instruction": "Write the weekly report."}],
        "retry": {"max_attempts": 2, "backoff_seconds": [60]},
        "overlap": "skip",
        "missed": {"policy": "skip", "late_limit_seconds": 600},
        "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-02T00:00:00Z",
        "source": "routine", "editable": true, "next_fire_at": "2026-12-16T14:00:00Z",
        "last_firing": null
    }))
    .expect("file")
}

fn opened() -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let mut app = t5_app("routine-editor");
    app.bots.push(routine_bot());
    app.update(AppEvent::RoutineFiles(Ok(vec![weekly()])));
    let (mut app, rx) = wired(app);
    app.open_routines_at(parse_rfc3339_secs("2026-12-16T13:00:00Z").expect("clock"));
    while rx.try_recv().is_ok() {}
    (app, rx)
}

fn select_file_row(app: &mut hutch_tui::app::App) {
    let index = app
        .work
        .routines
        .iter()
        .position(|row| row.id == "routine:weekly-report")
        .expect("row");
    app.work.routines_selected = index;
}

fn typed(app: &mut hutch_tui::app::App, text: &str) {
    for ch in text.chars() {
        press(app, KeyCode::Char(ch));
    }
}

fn screen(app: &hutch_tui::app::App) -> String {
    assert_frame_size(app, 120, 40)
}

#[test]
fn n_makes_a_new_routine_that_is_saved_off() {
    let (mut app, rx) = opened();
    select_file_row(&mut app);
    press(&mut app, KeyCode::Char('n'));
    match &app.overlay {
        Overlay::RoutineEdit(edit) => {
            assert_eq!(edit.agent, "alpha", "the selected row's assistant")
        }
        other => panic!("no editor: {other:?}"),
    }
    typed(&mut app, "daily-digest");
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "Daily digest");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "0 7 * * 1-5");
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "America/Edmonton");
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "Summarize what came in overnight.");
    let text = screen(&app);
    assert!(text.contains("New routine"), "{text}");
    assert!(text.contains("saved off"), "{text}");
    press_mod(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    match rx.try_recv().expect("save") {
        WorkerCommand::SaveRoutine {
            id,
            create,
            body,
            key,
        } => {
            assert!(create);
            assert_eq!(id, "daily-digest");
            assert!(key.starts_with("hutch-tui-routine-save-daily-digest-"));
            assert_eq!(
                body,
                json!({
                    "id": "daily-digest", "name": "Daily digest", "agent": "alpha",
                    "enabled": false,
                    "schedule": {"kind": "cron", "expression": "0 7 * * 1-5", "timezone": "America/Edmonton"},
                    "steps": [{"kind": "agent_turn", "instruction": "Summarize what came in overnight."}]
                })
            );
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn e_edits_a_routine_and_keeps_the_fields_the_editor_does_not_show() {
    let (mut app, rx) = opened();
    select_file_row(&mut app);
    press(&mut app, KeyCode::Char('e'));
    let text = screen(&app);
    assert!(text.contains("Edit routine · weekly-report"), "{text}");
    assert!(text.contains("3600"), "{text}");
    for _ in 0.."Weekly report".len() {
        press(&mut app, KeyCode::Backspace);
    }
    typed(&mut app, "Friday report");
    press_mod(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    match rx.try_recv().expect("save") {
        WorkerCommand::SaveRoutine {
            id, create, body, ..
        } => {
            assert!(!create);
            assert_eq!(id, "weekly-report");
            assert_eq!(body["name"], "Friday report");
            assert_eq!(body["enabled"], true);
            assert_eq!(
                body["retry"],
                json!({"max_attempts": 2, "backoff_seconds": [60]})
            );
            assert_eq!(body["overlap"], "skip");
            assert_eq!(body["stagger_seconds"], 30);
            assert_eq!(body["schedule"]["seconds"], 3600);
            for derived in ["source", "editable", "next_fire_at", "last_firing"] {
                assert!(body.get(derived).is_none(), "{derived} is not sent");
            }
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn ctrl_o_previews_and_a_refused_save_keeps_the_editor_open() {
    let (mut app, rx) = opened();
    select_file_row(&mut app);
    press(&mut app, KeyCode::Char('e'));
    press_mod(&mut app, KeyCode::Char('o'), KeyModifiers::CONTROL);
    assert!(matches!(
        rx.try_recv(),
        Ok(WorkerCommand::PreviewRoutine { .. })
    ));
    app.update(AppEvent::RoutinePreview(Ok(json!({
        "valid": true, "next": ["2026-12-16T14:00:30Z", "2026-12-16T15:00:30Z"],
        "stagger_offset_seconds": 30
    }))));
    let text = screen(&app);
    assert!(
        text.contains("next: 2026-12-16T14:00:30Z · 2026-12-16T15:00:30Z"),
        "{text}"
    );
    app.update(AppEvent::RoutineSaved(Err(Problem::new(
        422,
        "invalid_cron",
        "cron needs five fields",
    ))));
    assert!(matches!(app.overlay, Overlay::RoutineEdit(_)));
    assert!(screen(&app).contains("cron needs five fields"));
    app.update(AppEvent::RoutineSaved(Ok(
        json!({"id": "weekly-report", "enabled": true}),
    )));
    assert!(matches!(app.overlay, Overlay::None));
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("saved weekly-report")),
        "{:?}",
        app.notice
    );
}

#[test]
fn e_on_an_assistants_own_row_opens_no_editor() {
    let (mut app, rx) = opened();
    app.work.routines_selected = 0;
    press(&mut app, KeyCode::Char('e'));
    assert!(matches!(app.overlay, Overlay::None));
    assert!(rx.try_recv().is_err());
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("open the assistant")),
        "{:?}",
        app.notice
    );
}
fn lower_half_raw() -> Value {
    json!({
        "schema_version": "1.1.0", "id": "order-check", "name": "Order check", "agent": "alpha",
        "enabled": true, "schedule": {"kind": "manual"},
        "triggers": [{"kind": "webhook", "path": "/old"}],
        "steps": [
            {"kind": "agent_turn", "instruction": "Check"},
            {"kind": "wait", "seconds": 60},
            {"kind": "condition", "check": "page_changed", "url": "https://example.test/old"},
            {"kind": "notify", "text": "old"}
        ],
        "delivery": {"conversation": true, "feed": true, "phone": "off", "webhook": "off"},
        "failure_alert": {"after_failures": 3, "cooldown_seconds": 21600},
        "retry": {"max_attempts": 3, "backoff_seconds": [30, 120, 600]},
        "overlap": "queue_one",
        "missed": {"policy": "run_latest", "late_limit_seconds": 3600}
    })
}

#[test]
fn the_editor_shows_and_saves_the_lower_half_fields() {
    let (mut app, _rx) = opened();
    select_file_row(&mut app);
    press(&mut app, KeyCode::Char('e'));
    let text = screen(&app);
    for label in [
        "webhook path",
        "watcher source",
        "wait (seconds)",
        "only if page (URL)",
        "notify text",
        "alert after failures",
        "alert cooldown (hours)",
        "tries",
        "backoff seconds",
        "overlap",
        "missed runs",
        "results to Feed",
        "results to conversation",
    ] {
        assert!(text.contains(label), "missing {label:?} in\n{text}");
    }
    let raw = lower_half_raw();
    let mut edit = hutch_tui::work::routines::RoutineEdit::from_raw(&raw);
    edit.webhook = "/build/done".into();
    edit.condition_url = "https://example.test/new".into();
    edit.wait_seconds = "120".into();
    edit.notify_text = "new".into();
    edit.alert_after = "2".into();
    edit.alert_cooldown_hours = "3".into();
    edit.retry_attempts = "4".into();
    edit.retry_backoff = "15, 60".into();
    edit.overlap_skip = true;
    edit.missed_skip = true;
    edit.delivery_feed = false;
    edit.delivery_conversation = false;
    let body = edit.body(Some(&raw)).expect("body");
    assert_eq!(
        body["triggers"],
        json!([{"kind": "webhook", "path": "/build/done"}])
    );
    assert_eq!(body["steps"][1], json!({"kind": "wait", "seconds": 120}));
    assert_eq!(body["steps"][2]["url"], "https://example.test/new");
    assert_eq!(body["steps"][3]["text"], "new");
    assert_eq!(
        body["failure_alert"],
        json!({"after_failures": 2, "cooldown_seconds": 10800})
    );
    assert_eq!(
        body["retry"],
        json!({"max_attempts": 4, "backoff_seconds": [15, 60]})
    );
    assert_eq!(body["overlap"], "skip");
    assert_eq!(body["missed"]["policy"], "skip");
    assert_eq!(body["delivery"]["feed"], false);
    assert_eq!(body["delivery"]["conversation"], false);
}

#[test]
fn editing_keeps_a_routine_with_conversation_delivery_off_off() {
    let mut raw = lower_half_raw();
    raw["delivery"]["conversation"] = json!(false);
    let edit = hutch_tui::work::routines::RoutineEdit::from_raw(&raw);
    assert!(!edit.delivery_conversation);
    let body = edit.body(Some(&raw)).expect("body");
    assert_eq!(body["delivery"]["conversation"], false);
    assert_eq!(body["delivery"]["feed"], true);
}

#[test]
fn space_toggles_the_conversation_delivery_field() {
    let (mut app, _rx) = opened();
    select_file_row(&mut app);
    press(&mut app, KeyCode::Char('e'));
    let mut edit = match app.overlay.clone() {
        Overlay::RoutineEdit(edit) => edit,
        other => panic!("no editor: {other:?}"),
    };
    assert!(edit.delivery_conversation);
    edit.field = 19;
    app.overlay = Overlay::RoutineEdit(edit);
    press(&mut app, KeyCode::Char(' '));
    match &app.overlay {
        Overlay::RoutineEdit(edit) => assert!(!edit.delivery_conversation),
        other => panic!("no editor: {other:?}"),
    }
}
