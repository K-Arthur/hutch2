mod support;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::{Problem, RunDetail};
use hutch_tui::ui;
use hutch_tui::work::approval::ApprovalView;
use hutch_tui::work::private::PRIVATE_FRAME_LABEL;
use serde_json::json;
use support::t3::*;
use support::t4::*;
use support::t5::write_store_records;
use support::*;

const RUN_ID: &str = "private-100-77";
const SECRET: &str = "private salary question";

fn started_private_app() -> (App, Receiver<WorkerCommand>, PathBuf) {
    let mut app = t3_app();
    app.screen = Screen::Chat;
    app.active_chat_id = "main".into();
    let app_data = app.app_data.clone();
    let (mut app, rx) = wired(app);
    press_mod(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    type_text(&mut app, "private chat");
    let entries = app.palette_entries("private chat");
    assert!(
        entries.iter().any(|(label, _)| label == "Private chat"),
        "{entries:?}"
    );
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::PrivateChat);
    app.update(AppEvent::PrivateModel(Ok(cloud_model())));
    drain(&rx);
    type_text(&mut app, SECRET);
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::StartPrivateRun { .. }))
    );
    let run = private_run_summary(RUN_ID, "running", false, SECRET);
    app.update(AppEvent::PrivateRunCreated(Ok(run)));
    let commands = drain(&rx);
    assert!(commands.iter().any(|command| matches!(
        command,
        WorkerCommand::TrackPrivateRun { run_id: Some(id) } if id == RUN_ID
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        WorkerCommand::Subscribe { run_id, .. } if run_id == RUN_ID
    )));
    assert!(
        app.current_run.is_none(),
        "private run is not the public chat run"
    );
    assert!(app.runs.is_empty());
    (app, rx, app_data)
}

fn park_private_approval(app: &mut App, rx: &Receiver<WorkerCommand>) -> ApprovalView {
    app.update(AppEvent::SseRecord(chunk_record(1, "private answer part")));
    app.set_motion_time(120);
    app.tick_motion(120);
    let live = text(&ui::render(app, 120, 40));
    for needle in [
        SECRET,
        "private answer part",
        PRIVATE_FRAME_LABEL,
        "working",
    ] {
        assert!(live.contains(needle), "missing {needle:?}\n{live}");
    }
    let parked = private_approval(RUN_ID, &["approve_once", "approve_class", "deny"]);
    app.update(AppEvent::Approvals(Ok(vec![parked.clone()])));
    assert_eq!(app.focus, Focus::Stream);
    let frame = text(&ui::render(app, 120, 40));
    for needle in [
        PRIVATE_FRAME_LABEL,
        "WAITING ON YOU",
        "Write secret-notes.txt",
        "approval content is dropped when the run ends",
    ] {
        assert!(frame.contains(needle), "missing {needle:?}\n{frame}");
    }
    drain(rx);
    parked
}

fn assert_class_refused(app: &mut App, rx: &Receiver<WorkerCommand>, parked: &ApprovalView) {
    press(app, KeyCode::Char('c'));
    let decision = drain(rx)
        .into_iter()
        .find_map(|command| match command {
            WorkerCommand::DecideApproval { decision, .. } => Some(decision),
            _ => None,
        })
        .expect("approve_class command");
    assert_eq!(decision, "approve_class");
    app.update(AppEvent::ApprovalDecided {
        approval_id: parked.id.clone(),
        decision: "approve_class".into(),
        key: "private-key-12345678".into(),
        result: Err(Problem {
            status: 409,
            code: "private_approval_class_not_supported".into(),
            message: "a standing rule would outlive a private run; approve once or deny".into(),
            retryable: false,
        }),
    });
    assert_eq!(app.work.approvals[0].state, "pending");
    let refused = text(&ui::render(app, 120, 40));
    assert!(refused.contains("APPROVE CLASS REFUSED"), "{refused}");
    assert!(
        refused.contains("private_approval_class_not_supported"),
        "{refused}"
    );
    assert!(
        refused.contains("The approval is still") && refused.contains("pending"),
        "{refused}"
    );
}

fn approve_once_and_finish(app: &mut App, rx: &Receiver<WorkerCommand>, parked: ApprovalView) {
    press(app, KeyCode::Char('a'));
    assert!(drain(rx).iter().any(|command| matches!(
        command,
        WorkerCommand::DecideApproval { decision, .. } if decision == "approve_once"
    )));
    let mut approved = parked.clone();
    approved.state = "approved".into();
    approved.decision = Some("approve_once".into());
    app.update(AppEvent::ApprovalDecided {
        approval_id: parked.id.clone(),
        decision: "approve_once".into(),
        key: "private-key-87654321".into(),
        result: Ok(approved),
    });
    let approved_frame = text(&ui::render(app, 120, 40));
    assert!(approved_frame.contains("approved"), "{approved_frame}");
    assert!(!approved_frame.contains("refused"), "{approved_frame}");
    app.update(AppEvent::SseState(json!({
        "run_id": RUN_ID,
        "state": "completed",
        "terminal": true,
        "pending_approval_id": null
    })));
    let finished = text(&ui::render(app, 120, 40));
    assert!(finished.contains("completed"), "{finished}");
    assert!(finished.contains(PRIVATE_FRAME_LABEL), "{finished}");
}

fn close_and_check_clean(app: &mut App, rx: &Receiver<WorkerCommand>) {
    app.work.details.insert(
        RUN_ID.into(),
        RunDetail {
            run: app.private.run.clone().expect("private run"),
            ..Default::default()
        },
    );
    drain(rx);
    press_mod(app, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert_ne!(app.screen, Screen::PrivateChat);
    assert!(app.private.run.is_none());
    assert!(app.private.records.is_empty());
    assert!(app.private.prompt.is_empty());
    assert!(app.private.model.is_none() && !app.private.model_loaded);
    assert!(app.composer.is_empty());
    assert!(app.history.is_empty(), "private prompt entered history");
    assert!(app.runs.is_empty());
    assert!(app.current_run.is_none());
    assert!(app.work.approvals.is_empty());
    assert!(!app.work.details.contains_key(RUN_ID));
    assert!(
        app.public_chats()
            .iter()
            .all(|chat| !chat.title.contains(SECRET))
    );
    assert!(
        app.palette_entries("")
            .iter()
            .all(|(label, _)| !label.contains(SECRET))
    );
}

#[test]
fn private_sse_state_waiting_approval_refreshes_work_and_detail() {
    let (mut app, rx, _app_data) = started_private_app();
    app.update(AppEvent::SseState(json!({
        "run_id": RUN_ID,
        "state": "waiting_approval",
        "terminal": false,
        "pending_approval_id": "private-approval-1"
    })));
    let commands = drain(&rx);
    assert!(
        commands.iter().any(|command| matches!(
            command,
            WorkerCommand::TrackPrivateRun { run_id: Some(id) } if id == RUN_ID
        )),
        "{commands:?}"
    );
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, WorkerCommand::RefreshWork)),
        "{commands:?}"
    );
    let run = app.private.run.as_ref().expect("private run");
    assert_eq!(run.state, "waiting_approval");
    assert_eq!(
        run.pending_approval_id.as_deref(),
        Some("private-approval-1")
    );
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("waiting on you"), "{frame}");
}

fn write_tick_and_check_spend(app: &mut App, app_data: &Path) {
    let tick = json!({
        "schema_version": "1.2.0",
        "store_seq": 1,
        "run_id": RUN_ID,
        "type": "budget.tick",
        "occurred_at": format!("{}T10:00:00.000Z", hutch_tui::api::today_utc()),
        "source": {"kind": "provider", "ref": "proofcloud", "seq": 1, "direction": "in"},
        "payload": {
            "bot_id": "default",
            "cost": {
                "computed_usd": 0.000004,
                "priced_tokens": 10,
                "unpriced_tokens": 0,
                "pricing_available": true,
                "basis": "hutch_computed"
            }
        }
    });
    write_store_records(app_data, &[tick]);
    app.refresh_spend_store_records();
    app.open_spend_overlay();
    let spend = text(&ui::render(app, 120, 40));
    assert!(spend.contains("Private runs · cost only"), "{spend}");
    assert!(
        spend.contains("private-100-77") || spend.contains("77 "),
        "{spend}"
    );
    assert!(spend.contains("Today: $0.000004"), "{spend}");
    assert!(!spend.contains(SECRET), "{spend}");
}

#[test]
fn private_run_parks_refuses_class_approves_and_finishes() {
    let (mut app, rx, _app_data) = started_private_app();
    let parked = park_private_approval(&mut app, &rx);
    assert_class_refused(&mut app, &rx, &parked);
    approve_once_and_finish(&mut app, &rx, parked);
}

#[test]
fn closing_private_chat_leaves_nothing_and_spend_shows_cost_only() {
    let (mut app, rx, app_data) = started_private_app();
    let parked = park_private_approval(&mut app, &rx);
    assert_class_refused(&mut app, &rx, &parked);
    approve_once_and_finish(&mut app, &rx, parked);
    close_and_check_clean(&mut app, &rx);
    write_tick_and_check_spend(&mut app, &app_data);
}

fn state_event(state: &str, pending_approval: Option<&str>) -> serde_json::Value {
    let mut value = json!({"run_id": RUN_ID, "state": state, "terminal": false});
    if let Some(id) = pending_approval {
        value["pending_approval_id"] = json!(id);
    }
    value
}

/// What a state event costs: a full re-read of the run and a refresh of the work.
fn refreshes(commands: &[WorkerCommand]) -> (usize, usize) {
    let reads = commands
        .iter()
        .filter(|command| matches!(command, WorkerCommand::TrackPrivateRun { .. }))
        .count();
    let work = commands
        .iter()
        .filter(|command| matches!(command, WorkerCommand::RefreshWork))
        .count();
    (reads, work)
}

#[test]
fn a_private_state_event_that_changes_nothing_asks_for_nothing() {
    let (mut app, rx, _app_data) = started_private_app();
    // The daemon sends the state when the stream opens and again when it changes;
    // the run is already known to be running.
    app.update(AppEvent::SseState(state_event("running", None)));
    app.update(AppEvent::SseState(state_event("running", None)));
    let commands = drain(&rx);
    assert_eq!(refreshes(&commands), (0, 0), "{commands:?}");
}

#[test]
fn a_private_state_that_changes_is_read_once_however_often_it_is_repeated() {
    let (mut app, rx, _app_data) = started_private_app();
    for _ in 0..3 {
        app.update(AppEvent::SseState(state_event(
            "waiting_approval",
            Some("private-approval-1"),
        )));
    }
    let commands = drain(&rx);
    assert_eq!(refreshes(&commands), (1, 1), "{commands:?}");
}

#[test]
fn a_new_approval_in_the_same_state_is_a_change() {
    let (mut app, rx, _app_data) = started_private_app();
    app.update(AppEvent::SseState(state_event(
        "waiting_approval",
        Some("a-1"),
    )));
    app.update(AppEvent::SseState(state_event(
        "waiting_approval",
        Some("a-2"),
    )));
    let commands = drain(&rx);
    assert_eq!(refreshes(&commands), (2, 2), "{commands:?}");
}

fn waiting_run() -> hutch_tui::model::RunSummary {
    let mut run = private_run_summary(RUN_ID, "waiting_approval", false, SECRET);
    run.pending_approval_id = Some("a-1".into());
    run
}

#[test]
fn a_repeated_state_is_read_again_when_the_last_read_failed() {
    let (mut app, rx, _app_data) = started_private_app();
    app.update(AppEvent::SseState(state_event(
        "waiting_approval",
        Some("a-1"),
    )));
    assert_eq!(refreshes(&drain(&rx)), (1, 1));
    // The read that would bring the approval into the timeline fails.
    app.update(AppEvent::RunDetail {
        run_id: RUN_ID.into(),
        result: Err(Problem {
            status: 503,
            code: "busy".into(),
            message: "the daemon is busy".into(),
            retryable: true,
        }),
    });
    drain(&rx);
    // The daemon repeats the state. The run already says so, but the timeline never
    // learned it, so it is read again and not skipped.
    app.update(AppEvent::SseState(state_event(
        "waiting_approval",
        Some("a-1"),
    )));
    let commands = drain(&rx);
    assert_eq!(refreshes(&commands), (1, 1), "{commands:?}");
    // Once a read has succeeded the same event is a repeat again.
    app.update(AppEvent::SseState(state_event(
        "waiting_approval",
        Some("a-1"),
    )));
    app.update(AppEvent::RunDetail {
        run_id: RUN_ID.into(),
        result: Ok(detail(waiting_run(), Vec::new())),
    });
    drain(&rx);
    app.update(AppEvent::SseState(state_event(
        "waiting_approval",
        Some("a-1"),
    )));
    assert_eq!(refreshes(&drain(&rx)), (0, 0));
}
