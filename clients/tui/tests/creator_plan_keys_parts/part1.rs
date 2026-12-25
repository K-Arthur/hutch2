use std::sync::mpsc::{Receiver, channel};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::app::App;
use hutch_tui::events::{InputEvent, WorkerCommand};
use hutch_tui::ui::render;
use hutch_tui::work::creator::{CreatorJob, CreatorPane, CreatorSnapshot};
use hutch_tui::work::creator_flow::{HardNoEdit, PlanDecision, PlanOutcome, PlanSnapshot};
use hutch_tui::work::creator_plan::PlanCard;
use hutch_tui::work::creator_qc::QcCard;
use hutch_tui::work::creator_style::StyleCard;
use serde_json::{Value, json};

fn plan(approval: &str, state: &str, audit_passed: bool) -> PlanCard {
    PlanCard::from_json(&json!({
        "edit_plan_id": "ep_1", "project_id": "prj_1", "state": state, "revision": 2, "plan_hash": "sha256:abc",
        "cut_list": [
            { "segment_id": "seg_01", "action": "keep", "timeline_in_us": 0, "timeline_out_us": 4_000_000, "reason": "base_cut" },
            { "segment_id": "seg_02", "action": "drop", "timeline_in_us": 4_000_000, "timeline_out_us": 6_000_000, "reason": "silence" }
        ],
        "b_roll_slots": [{ "slot_id": "b1", "source": "generated", "estimated_cost_usd": 0.4 }],
        "chapter_markers": [{ "at_us": 0, "label": "Intro" }],
        "proposed_shorts": [{ "short_id": "short_01", "hook_text": "The hook", "start_us": 0, "end_us": 3_000_000, "aspect": "9:16", "target_platforms": ["youtube_short"] }],
        "approval": { "state": approval },
        "hard_no_audit": { "passed": audit_passed, "violations": if audit_passed { json!([]) } else { json!([{ "rule": "no_all_caps_captions", "detail": "Captions are in all caps" }]) } }
    }))
}

fn style() -> StyleCard {
    StyleCard::from_json(&json!({
        "profile_id": "style_default", "name": "Mine", "version": 3, "confirmed_at": "t",
        "hard_no": [
            { "id": "hn_caps", "rule": "no_all_caps_captions", "scope": "captions", "severity": "block" },
            { "id": "hn_zoom", "rule": "no_fast_zoom_cuts", "scope": "zoom", "severity": "warn" }
        ]
    }))
}

fn qc(ready: bool) -> QcCard {
    let findings = if ready {
        json!([])
    } else {
        json!([
            { "finding_id": "qc_001", "kind": "loudness_violation", "severity": "block", "at_us": 0, "resolution": "pending",
              "evidence": { "frame_timestamps_us": [0, 150000] } }
        ])
    };
    QcCard::from_report(
        &json!({
            "qc_id": "qc_9", "path": "renders/launch-final-x.mp4", "ready_for_delivery": ready,
            "checks_run": ["ebur128_loudness"], "sync_offset_ms": 12.0,
            "loudness": { "integrated_lufs": -21.8, "true_peak_dbtp": -20.3 }, "findings": findings
        }),
        Some(true),
    )
}

fn app_with(plan: PlanCard) -> (App, Receiver<WorkerCommand>) {
    let (tx, rx) = channel();
    let mut app = App::new(true);
    app.worker_tx = Some(tx);
    app.open_creator(Some(CreatorPane::Plan));
    app.apply_creator_plan_snapshot(Ok(PlanSnapshot {
        plans: vec![plan],
        style: Some(style()),
        errors: vec![],
    }));
    drain(&rx);
    (app, rx)
}

fn drain(rx: &Receiver<WorkerCommand>) -> Vec<WorkerCommand> {
    rx.try_iter().collect()
}

fn key(app: &mut App, code: KeyCode) {
    app.handle_input(InputEvent::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

fn press(app: &mut App, ch: char) {
    key(app, KeyCode::Char(ch));
}

fn notice(app: &App) -> String {
    app.notice.clone().unwrap_or_default()
}

fn screen(app: &App, w: usize, h: usize) -> String {
    let buf = render(app, w, h);
    (0..h)
        .map(|y| {
            (0..w)
                .filter_map(|x| buf.get(x, y).map(|c| c.ch))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn enter_never_approves_and_d_a_x_are_the_only_decision_keys() {
    let (mut app, rx) = app_with(plan("pending", "awaiting_confirmation", true));
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Char(' '));
    assert!(drain(&rx).is_empty(), "Enter and Space decide nothing");
    press(&mut app, 'd');
    press(&mut app, 'a');
    press(&mut app, 'x');
    let sent = drain(&rx);
    let kinds: Vec<PlanDecision> = sent
        .iter()
        .map(|c| match c {
            WorkerCommand::CreatorPlanDecide {
                kind,
                plan_id,
                project_id,
            } => {
                assert_eq!((plan_id.as_str(), project_id.as_str()), ("ep_1", "prj_1"));
                *kind
            }
            _ => panic!("only decisions expected"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            PlanDecision::ApproveDraft,
            PlanDecision::ApproveFinal,
            PlanDecision::Reject
        ]
    );
}

#[test]
fn a_blocked_plan_cannot_be_approved_but_can_be_rejected() {
    let (mut app, rx) = app_with(plan("pending", "awaiting_confirmation", false));
    press(&mut app, 'a');
    press(&mut app, 'd');
    assert!(drain(&rx).is_empty());
    assert!(
        notice(&app).contains("blocked by your hard-no rules")
            && notice(&app).contains("Captions are in all caps"),
        "{}",
        notice(&app)
    );
    press(&mut app, 'x');
    assert!(matches!(
        drain(&rx)[..],
        [WorkerCommand::CreatorPlanDecide {
            kind: PlanDecision::Reject,
            ..
        }]
    ));
}

#[test]
fn an_approved_plan_only_renders_and_a_rejected_one_does_nothing() {
    let (mut approved, rx) = app_with(plan("approved", "approved", true));
    press(&mut approved, 'a');
    press(&mut approved, 'd');
    press(&mut approved, 'x');
    let kinds: Vec<PlanDecision> = drain(&rx)
        .into_iter()
        .filter_map(|c| match c {
            WorkerCommand::CreatorPlanDecide { kind, .. } => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        [PlanDecision::RenderFinal, PlanDecision::RenderDraft],
        "x on an approved plan is refused"
    );
    assert!(
        notice(&approved).contains("already approved"),
        "{}",
        notice(&approved)
    );
    let (mut rejected, rx) = app_with(plan("denied", "rejected", true));
    press(&mut rejected, 'd');
    assert!(drain(&rx).is_empty());
    assert!(notice(&rejected).contains("rejected"));
}

#[test]
fn t_asks_for_the_opposite_of_the_selected_row_against_the_current_plan_hash() {
    let (mut app, rx) = app_with(plan("pending", "awaiting_confirmation", true));
    press(&mut app, 'j');
    press(&mut app, 't');
    let sent = drain(&rx);
    let [
        WorkerCommand::CreatorPlanRevise {
            plan_id,
            base_plan_hash,
            change,
        },
    ] = &sent[..]
    else {
        panic!("one revise: {}", sent.len())
    };
    assert_eq!(
        (plan_id.as_str(), base_plan_hash.as_str()),
        ("ep_1", "sha256:abc")
    );
    assert_eq!(
        change,
        &json!({ "op": "update_cut", "segment_id": "seg_02", "action": "keep" })
    );
    press(&mut app, 'j');
    press(&mut app, 'j');
    press(&mut app, 't');
    let [WorkerCommand::CreatorPlanRevise { change, .. }] = &drain(&rx)[..] else {
        panic!("one revise")
    };
    assert_eq!(change["op"], "toggle_short");
    let (mut done, rx) = app_with(plan("approved", "approved", true));
    press(&mut done, 't');
    assert!(
        drain(&rx).is_empty(),
        "an approved plan is not edited in place"
    );
}

#[test]
fn panes_four_to_six_are_reachable_by_number_and_tab_and_load_lazily() {
    let (tx, rx) = channel();
    let mut app = App::new(true);
    app.worker_tx = Some(tx);
    app.open_creator(Some(CreatorPane::Jobs));
    assert!(
        matches!(drain(&rx)[..], [WorkerCommand::CreatorRefresh]),
        "opening Jobs reads jobs only"
    );
    press(&mut app, '4');
    assert_eq!(app.work.creator.pane, CreatorPane::Plan);
    assert!(
        matches!(drain(&rx)[..], [WorkerCommand::CreatorPlanRefresh]),
        "the first visit reads the plans"
    );
    press(&mut app, '5');
    press(&mut app, '6');
    assert_eq!(app.work.creator.pane, CreatorPane::Style);
    assert!(
        matches!(
            drain(&rx)[..],
            [
                WorkerCommand::CreatorPlanRefresh,
                WorkerCommand::CreatorPlanRefresh
            ]
        ),
        "not loaded yet, so each visit asks again"
    );
    app.apply_creator_plan_snapshot(Ok(PlanSnapshot::default()));
    press(&mut app, '4');
    assert!(
        drain(&rx).is_empty(),
        "once loaded, visiting a pane reads nothing"
    );
    for expected in [
        CreatorPane::Check,
        CreatorPane::Style,
        CreatorPane::Jobs,
        CreatorPane::Queue,
    ] {
        key(&mut app, KeyCode::Tab);
        assert_eq!(app.work.creator.pane, expected);
    }
}

#[test]
fn studio_lands_on_a_waiting_plan_once_unless_the_person_chose_a_pane() {
    let (tx, rx) = channel();
    let mut app = App::new(true);
    app.worker_tx = Some(tx);
    app.execute_creator_slash("/studio");
    let sent = drain(&rx);
    assert!(
        sent.iter()
            .any(|c| matches!(c, WorkerCommand::CreatorPlanRefresh))
    );
    app.apply_creator_plan_snapshot(Ok(PlanSnapshot {
        plans: vec![plan("pending", "awaiting_confirmation", true)],
        ..PlanSnapshot::default()
    }));
    assert_eq!(
        app.work.creator.pane,
        CreatorPane::Plan,
        "the waiting plan is the first thing shown"
    );
    let mut chosen = App::new(true);
    chosen.execute_creator_slash("/studio");
    press(&mut chosen, '2');
    chosen.apply_creator_plan_snapshot(Ok(PlanSnapshot {
        plans: vec![plan("pending", "awaiting_confirmation", true)],
        ..PlanSnapshot::default()
    }));
    assert_eq!(
        chosen.work.creator.pane,
        CreatorPane::Queue,
        "a pane the person picked is left alone"
    );
    let mut quiet = App::new(true);
    quiet.execute_creator_slash("/queue");
    quiet.apply_creator_plan_snapshot(Ok(PlanSnapshot {
        plans: vec![plan("pending", "awaiting_confirmation", true)],
        ..PlanSnapshot::default()
    }));
    assert_eq!(quiet.work.creator.pane, CreatorPane::Queue);
}

fn job(state: &str, output: &str) -> CreatorJob {
    CreatorJob {
        job_id: "job-7".into(),
        output: output.into(),
        state: state.into(),
        percent: 100.0,
        fps: 0.0,
        eta_seconds: 0.0,
        encoder: String::new(),
        error: String::new(),
        verified: state == "completed",
    }
}
