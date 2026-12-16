mod support;

use std::sync::mpsc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::app::{App, Focus, Overlay, Screen};
use hutch_tui::events::{InputEvent, WorkerCommand};
use hutch_tui::model::Problem;
use hutch_tui::ui;
use hutch_tui::work::{ActivityPane, RunPane};
use serde_json::json;
use support::*;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn key_mod(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

fn wired(mut app: App) -> (App, mpsc::Receiver<WorkerCommand>) {
    let (tx, rx) = mpsc::channel();
    app.worker_tx = Some(tx);
    (app, rx)
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_input(InputEvent::Key(key(code)));
}

fn press_mod(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    app.handle_input(InputEvent::Key(key_mod(code, modifiers)));
}

fn pending_write() -> (
    hutch_tui::model::RunDetail,
    hutch_tui::work::approval::ApprovalView,
) {
    let approval = approval(
        "a-write",
        "run-12",
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "approve_class", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-write",
    );
    let events = vec![
        policy_event(1, 1, "a-write", "pd-write"),
        approval_event(2, 2, &approval),
        tool_proposed_event(3, 3, "t1", "write_file", "notes.txt"),
    ];
    (
        detail(
            run_summary("run-12", "waiting_approval", false, "Tidy notes"),
            events,
        ),
        approval,
    )
}

fn chat_with_approval(app: &mut App) -> String {
    let (run, approval) = pending_write();
    set_chat_run(app, run, vec![approval.clone()]);
    app.work.batch_setting = false;
    let index = approval_index(app, &approval.id);
    app.focus = Focus::Stream;
    app.stream_focus = Some(index);
    approval.id
}

#[test]
fn enter_never_decides_and_a_deny_c_send_the_lifecycle_call() {
    let app = base_app();
    let (mut app, rx) = wired(app);
    let id = chat_with_approval(&mut app);
    press(&mut app, KeyCode::Enter);
    assert!(rx.try_recv().is_err(), "Enter decided an approval");
    press(&mut app, KeyCode::Char('a'));
    match rx.try_recv().expect("approve_once command") {
        WorkerCommand::DecideApproval {
            approval,
            decision,
            key,
        } => {
            assert_eq!(approval.id, id);
            assert_eq!(decision, "approve_once");
            assert!(key.len() >= 8);
        }
        other => panic!("expected DecideApproval, got {other:?}"),
    }
    assert_eq!(
        app.work.inflight.get(&id).map(String::as_str),
        Some("approve_once")
    );

    let (mut app, rx) = wired(base_app());
    chat_with_approval(&mut app);
    press(&mut app, KeyCode::Char('d'));
    match rx.try_recv().expect("deny command") {
        WorkerCommand::DecideApproval { decision, .. } => assert_eq!(decision, "deny"),
        other => panic!("expected DecideApproval, got {other:?}"),
    }

    let (mut app, rx) = wired(base_app());
    chat_with_approval(&mut app);
    press(&mut app, KeyCode::Char('c'));
    match rx.try_recv().expect("approve_class command") {
        WorkerCommand::DecideApproval { decision, .. } => assert_eq!(decision, "approve_class"),
        other => panic!("expected DecideApproval, got {other:?}"),
    }
}

#[test]
fn approve_class_is_refused_in_the_surface_for_barred_classes() {
    let (mut app, rx) = wired(base_app());
    chat_with_approval(&mut app);
    let approval = app.work.approvals[0].clone();
    app.work.approvals[0] = hutch_tui::work::approval::ApprovalView {
        action: hutch_tui::work::approval::ApprovalAction {
            class: "delete".into(),
            tool: "shell".into(),
        },
        ..approval.clone()
    };
    app.work.refusals.insert(
        approval.id.clone(),
        "denied_barred_class: a delete action cannot have a standing rule".into(),
    );
    let index = approval_index(&app, &approval.id);
    app.stream_focus = Some(index);
    press(&mut app, KeyCode::Char('c'));
    assert!(rx.try_recv().is_err(), "c sent an unoffered approve_class");
    assert!(app.notice.as_deref().unwrap_or("").contains("not offered"));
    app.update(hutch_tui::events::AppEvent::ApprovalDecided {
        approval_id: approval.id.clone(),
        decision: "approve_class".into(),
        key: "key-12345678".into(),
        result: Err(Problem {
            status: 409,
            code: "denied_barred_class".into(),
            message: "delete is a barred class".into(),
            retryable: false,
        }),
    });
    assert_eq!(app.work.approvals[0].state, "pending");
    assert!(app.work.refusals.contains_key(&approval.id));
    let full = text(&ui::render(&app, 120, 40));
    assert!(full.contains("denied_barred_class"), "{full}");
    assert!(full.contains("still pending"), "{full}");
    press(&mut app, KeyCode::Char('a'));
    let mut decided = false;
    while let Ok(command) = rx.try_recv() {
        if let WorkerCommand::DecideApproval { decision, .. } = command
            && decision == "approve_once"
        {
            decided = true;
        }
    }
    assert!(decided, "approve once was not sent after the refusal");
}

#[test]
fn batch_approves_each_pending_item_with_its_own_key_and_skips_expired() {
    let (mut app, rx) = wired(base_app());
    let (run, approvals) = support::fixtures::batch_input_fixture();
    set_chat_run(&mut app, run, approvals);
    let index = batch_index(&app);
    app.focus = Focus::Stream;
    app.stream_focus = Some(index);
    press(&mut app, KeyCode::Char('A'));
    let mut keys = Vec::new();
    while let Ok(command) = rx.try_recv() {
        match command {
            WorkerCommand::DecideApproval { decision, key, .. } => {
                assert_eq!(decision, "approve_once");
                keys.push(key);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(keys.len(), 2, "expired item must not be decided");
    assert_ne!(keys[0], keys[1]);
    app.work.inflight.clear();
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.work.batch_selected, 1);
    press(&mut app, KeyCode::Char('a'));
    assert!(matches!(
        rx.try_recv(),
        Ok(WorkerCommand::DecideApproval { decision, .. }) if decision == "approve_once"
    ));
}

#[test]
fn standing_rules_revoke_asks_once_and_edit_patches_through_the_channel() {
    let (mut app, rx) = wired(base_app());
    app.screen = Screen::Activity;
    app.focus = Focus::RulesList;
    app.work.activity_focus = ActivityPane::Rules;
    app.work.rules = vec![rule("rule-1", "write", "~/notes", 5)];
    app.work.rules_loaded = true;
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(app.work.rule_confirm.as_deref(), Some("rule-1"));
    assert!(rx.try_recv().is_err());
    press(&mut app, KeyCode::Esc);
    assert!(app.work.rule_confirm.is_none());
    press(&mut app, KeyCode::Char('x'));
    press(&mut app, KeyCode::Char('y'));
    match rx.try_recv().expect("revoke command") {
        WorkerCommand::RevokeRule { rule_id, key } => {
            assert_eq!(rule_id, "rule-1");
            assert!(key.len() >= 8);
        }
        other => panic!("expected RevokeRule, got {other:?}"),
    }
    press(&mut app, KeyCode::Char('e'));
    assert!(matches!(app.overlay, Overlay::RuleEdit(_)));
    press(&mut app, KeyCode::Enter);
    match rx.try_recv().expect("edit command") {
        WorkerCommand::EditRule {
            rule_id,
            patch,
            key,
        } => {
            assert_eq!(rule_id, "rule-1");
            assert_eq!(patch.get("max_uses").and_then(|v| v.as_u64()), Some(100));
            assert!(key.len() >= 8);
        }
        other => panic!("expected EditRule, got {other:?}"),
    }
}

#[test]
fn spend_overlay_opens_from_any_screen_and_caps_edit_preserves_classes() {
    let (mut app, rx) = wired(base_app());
    app.screen = Screen::RunDetail;
    press_mod(&mut app, KeyCode::Char('.'), KeyModifiers::CONTROL);
    assert!(matches!(app.overlay, Overlay::Spend { form: None, .. }));
    assert!(matches!(rx.try_recv(), Ok(WorkerCommand::RefreshSpend)));
    app.caps
        .as_mut()
        .expect("caps")
        .caps
        .per_action_class_usd
        .insert("read".into(), 0.2);
    press(&mut app, KeyCode::Char('e'));
    assert!(matches!(app.overlay, Overlay::Spend { form: Some(_), .. }));
    for _ in 0..3 {
        press(&mut app, KeyCode::Backspace);
    }
    for ch in "0.75".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Enter);
    match rx.try_recv().expect("caps command") {
        WorkerCommand::UpdateCaps { caps, key } => {
            assert_eq!(caps.get("per_run_usd").and_then(|v| v.as_f64()), Some(0.75));
            assert_eq!(caps.get("per_day_usd").and_then(|v| v.as_f64()), Some(3.0));
            assert_eq!(
                caps.pointer("/per_action_class_usd/read")
                    .and_then(|v| v.as_f64()),
                Some(0.2)
            );
            assert!(key.len() >= 8);
        }
        other => panic!("expected UpdateCaps, got {other:?}"),
    }
}

#[test]
fn receipts_record_and_full_diff_open_from_their_screens() {
    let mut app = base_app();
    let approval = approval(
        "a-1",
        "run-12",
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "approve_class", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-1",
    );
    let events = vec![
        support::approval_event(1, 1, &approval),
        tool_proposed_event(2, 2, "t1", "write_file", "notes.txt"),
        executed_event(3, 3, "t1", "write_file", "receipt-t1", "a-1"),
    ];
    let run = detail(run_summary("run-12", "completed", true, "Tidy"), events);
    app.work.details.insert("run-12".into(), run);
    app.work.approvals = vec![approval];
    app.screen = Screen::RunDetail;
    app.work.run_detail_run = Some("run-12".into());
    app.focus = Focus::RunSteps;
    press(&mut app, KeyCode::Char('r'));
    assert_eq!(app.work.run_focus, RunPane::Receipts);
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::Receipt { .. }));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
    press(&mut app, KeyCode::Char('v'));
    assert!(matches!(app.overlay, Overlay::RunRecord { .. }));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Chat);
}

#[test]
fn coding_diff_screen_opens_from_the_chat_stream() {
    let mut app = base_app();
    let coding_run = detail(
        run_summary("run-13", "completed", true, "Fix code"),
        vec![
            json!({"type": "tool.proposed", "run_seq": 1, "store_seq": 1,
            "payload": {"tool_call_id": "t1", "tool_name": "edit_file",
                "raw_input": {"path": "src/lib.rs", "old_string": "a", "new_string": "b"}}}),
        ],
    );
    app.work.details.insert("run-13".into(), coding_run);
    app.screen = Screen::Chat;
    app.current_run = Some(run_summary("run-13", "completed", true, "Fix code"));
    app.records = vec![
        json!({"type": "tool.proposed", "run_seq": 1, "store_seq": 1,
        "payload": {"tool_call_id": "t1", "tool_name": "edit_file",
            "raw_input": {"path": "src/lib.rs", "old_string": "a", "new_string": "b"}}}),
    ];
    app.focus = Focus::Stream;
    app.stream_focus = Some(0);
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.screen, Screen::Coding);
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::FullDiff { .. }));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Chat);
}

#[test]
fn palette_spend_action_keeps_the_spend_overlay_open() {
    let mut app = base_app();
    press_mod(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    for ch in "spend".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::Spend { form: None, .. }));
}

#[test]
fn go_to_activity_opens_screen_03_by_keyboard() {
    let mut app = base_app();
    press_mod(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    assert!(matches!(app.overlay, Overlay::GoTo { selected: 0 }));
    press(&mut app, KeyCode::Char('2'));
    assert_eq!(app.screen, Screen::Activity);
    assert_eq!(app.overlay, Overlay::None);
}
