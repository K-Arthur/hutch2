mod support;

use hutch_tui::app::{Focus, Overlay, Screen};
use hutch_tui::model::{Cost, RunSummary};
use hutch_tui::ui;
use hutch_tui::work::ActivityPane;
use serde_json::json;
use support::*;

fn pending_write_run() -> (
    hutch_tui::model::RunDetail,
    Vec<hutch_tui::work::approval::ApprovalView>,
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
            run_summary("run-12", "waiting_approval", false, "Tidy my notes"),
            events,
        ),
        vec![approval],
    )
}

#[test]
fn approval_prompt_renders_at_120x40_and_compact_without_clipping() {
    let mut app = base_app();
    let (run, approvals) = pending_write_run();
    set_chat_run(&mut app, run, approvals);
    app.work.batch_setting = false;
    let index = approval_index(&app, "a-write");
    app.focus = Focus::Stream;
    app.stream_focus = Some(index);
    let full = text(&ui::render(&app, 120, 40));
    for label in [
        "WAITING ON YOU",
        "approve once",
        "approve class",
        "deny",
        "view record",
        "receipts",
        "Why:",
        "park_new_consequential_action",
        "Cost so far",
        "Recommendation:",
        "expires in",
    ] {
        assert!(full.contains(label), "missing {label:?}\n{full}");
    }
    let compact = ui::render(&app, 80, 24);
    let compact_text = text(&compact);
    for label in ["approve once", "deny", "Why:", "expires in"] {
        assert!(
            compact_text.contains(label),
            "missing {label:?}\n{compact_text}"
        );
    }
    assert!(!compact_text.contains("THIS CHAT"));
    for line in compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
}

#[test]
fn barred_and_batch_forms_render_together() {
    let mut app = base_app();
    let (run, approvals) = support::fixtures::barred_batch();
    set_chat_run(&mut app, run, approvals);
    app.work.rules_loaded = true;
    let batch = batch_index(&app);
    app.focus = Focus::Stream;
    app.stream_focus = Some(batch);
    let full = text(&ui::render(&app, 120, 40));
    for label in [
        "APPROVE CLASS REFUSED",
        "denied_barred_class",
        "approve once",
        "deny",
        "BATCHED FOR YOUR BRIEF",
        "approve all",
        "view each",
        "Regret (30d)",
    ] {
        assert!(full.contains(label), "missing {label:?}\n{full}");
    }
}

#[test]
fn activity_screen_renders_rules_and_regret() {
    let mut app = base_app();
    let (detail, approved, revoked_rule) = support::fixtures::activity_fixture();
    app.screen = Screen::Activity;
    app.focus = Focus::RulesList;
    app.work.activity_focus = ActivityPane::Rules;
    app.work.approvals = vec![approved];
    app.work.approvals_loaded = true;
    app.work.rules = vec![revoked_rule];
    app.work.rules_loaded = true;
    app.work.details.insert("run-12".into(), detail);
    app.work.rule_selected = 0;
    let full = text(&ui::render(&app, 120, 40));
    for label in [
        "Activity · Approvals & Rules",
        "Every action paired with its policy receipt",
        "Standing rules",
        "rule-1",
        "revoked",
        "uses left",
        "x revoke",
        "Regret (30d)",
        "1 of 1 approved decisions later undone (100%)",
        "Pay, sign, delete and new sends can never become standing rules.",
    ] {
        assert!(full.contains(label), "missing {label:?}\n{full}");
    }
    let compact = text(&ui::render(&app, 80, 24));
    for label in ["Activity", "Standing rules", "revoked", "Regret"] {
        assert!(compact.contains(label), "missing {label:?}\n{compact}");
    }
    assert!(!compact.contains("THIS CHAT"));
}

#[test]
fn spend_overlay_shows_unknown_never_zero_and_caps() {
    let mut app = base_app();
    let known_run = RunSummary {
        id: "run-known".into(),
        bot_id: "default".into(),
        state: "completed".into(),
        terminal: true,
        prompt: "Known cost".into(),
        created_at: format!("{}T09:00:00.000Z", hutch_tui::api::today_utc()),
        cost: Cost::default(),
        ..RunSummary::default()
    };
    let unknown_run = RunSummary {
        id: "run-unknown".into(),
        bot_id: "default".into(),
        state: "completed".into(),
        terminal: true,
        prompt: "Unpriced cost".into(),
        created_at: format!("{}T10:00:00.000Z", hutch_tui::api::today_utc()),
        cost: Cost::default(),
        ..RunSummary::default()
    };
    let mut known_tick = budget_event(1, 1, Some(0.25), 0);
    known_tick["occurred_at"] = json!(format!("{}T09:30:00.000Z", hutch_tui::api::today_utc()));
    let mut unknown_tick = budget_event(1, 2, None, 5);
    unknown_tick["occurred_at"] = json!(format!("{}T10:30:00.000Z", hutch_tui::api::today_utc()));
    let known = detail(known_run.clone(), vec![known_tick]);
    let unknown = detail(unknown_run.clone(), vec![unknown_tick]);
    app.runs = vec![unknown_run.clone(), known_run.clone()];
    app.work.details.insert("run-known".into(), known);
    app.work.details.insert("run-unknown".into(), unknown);
    app.overlay = Overlay::Spend {
        scroll: 0,
        form: None,
    };
    let full = text(&ui::render(&app, 120, 40));
    for label in [
        "Spend · today",
        "Today: unknown",
        "known",
        "unknown",
        "unknown",
        "Per-run cap: $0.50",
        "Per-day cap: $2.00",
        "Unpriced runs",
        "never shown as $0.00",
    ] {
        assert!(full.contains(label), "missing {label:?}\n{full}");
    }
    assert!(!full.contains("Today: $0.00"), "{full}");
    let compact = text(&ui::render(&app, 80, 24));
    for label in ["Spend · today", "Per-run cap", "unknown"] {
        assert!(compact.contains(label), "missing {label:?}\n{compact}");
    }
}

#[test]
fn run_detail_and_receipts_render_real_records_and_traces() {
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
        json!({"type": "run.started", "run_seq": 1, "store_seq": 1,
            "occurred_at": "2026-12-15T12:00:00.000Z",
            "payload": {"prompt": "Tidy notes", "backend": "zeroclaw"}}),
        policy_event(2, 2, "a-1", "pd-1"),
        approval_event(3, 3, &approval),
        tool_proposed_event(4, 4, "t1", "write_file", "notes.txt"),
        json!({"type": "approval.decided", "run_seq": 5, "store_seq": 5,
            "occurred_at": "2026-12-15T12:01:00.000Z",
            "payload": {"approval_id": "a-1", "decision": "approve_once",
                "decided_by": "client", "decided_at": "2026-12-15T12:01:00.000Z"}}),
        executed_event(6, 6, "t1", "write_file", "receipt-t1", "a-1"),
        json!({"type": "run.ended", "run_seq": 7, "store_seq": 7,
            "occurred_at": "2026-12-15T12:00:05.000Z",
            "payload": {"stop_reason": "end_turn", "content": "done", "content_matches": true,
                "ended_at": "2026-12-15T12:00:05.000Z", "terminal": true}}),
    ];
    let run = detail(
        run_summary("run-12", "completed", true, "Tidy notes"),
        events,
    );
    app.screen = Screen::RunDetail;
    app.focus = Focus::RunSteps;
    app.work.run_detail_run = Some("run-12".into());
    app.work.details.insert("run-12".into(), run);
    let full = text(&ui::render(&app, 120, 40));
    for label in [
        "Run 12",
        "read from the store, not from memory",
        "TOTAL not recorded",
        "Run steps & approvals",
        "write_file",
        "approved once",
        "Receipts · run 12",
        "receipt-t1",
        "executed",
        "store #6",
    ] {
        assert!(full.contains(label), "missing {label:?}\n{full}");
    }
    app.work.run_focus = hutch_tui::work::RunPane::Receipts;
    app.focus = Focus::Receipts;
    let compact = text(&ui::render(&app, 80, 24));
    for label in ["Run 12", "Receipts", "receipt-t1"] {
        assert!(compact.contains(label), "missing {label:?}\n{compact}");
    }
    assert!(!compact.contains("THIS CHAT"));
}

#[test]
fn interrupted_and_cancelled_run_details_never_show_done() {
    for state in ["interrupted", "cancelled"] {
        let mut app = base_app();
        let run = hutch_tui::model::RunSummary {
            state: state.into(),
            terminal: true,
            stop_reason: Some(
                if state == "cancelled" {
                    "cancelled"
                } else {
                    "error"
                }
                .into(),
            ),
            ..run_summary("run-12", state, true, "Stopped work")
        };
        let detail = detail(
            run,
            vec![
                json!({"type": "run.started", "run_seq": 1, "store_seq": 1,
                "payload": {"prompt": "Stopped work", "backend": "zeroclaw"}}),
                tool_proposed_event(2, 2, "t1", "write_file", "notes.txt"),
                json!({"type": "run.ended", "run_seq": 3, "store_seq": 3,
                    "payload": {"stop_reason": if state == "cancelled" { "cancelled" } else { "error" }}}),
            ],
        );
        app.screen = Screen::RunDetail;
        app.focus = Focus::RunSteps;
        app.work.run_detail_run = Some("run-12".into());
        app.work.details.insert("run-12".into(), detail);
        let full = text(&ui::render(&app, 120, 40));
        assert!(full.contains(state), "{full}");
        assert!(!full.contains("✓ done"), "{full}");
        assert!(full.contains("proposed · no execution record"), "{full}");
    }
}

#[test]
fn coding_screen_renders_record_derived_diff_and_names_the_gap() {
    let mut app = base_app();
    let events = vec![
        json!({"type": "run.started", "run_seq": 1, "store_seq": 1,
            "payload": {"prompt": "Fix the dedupe bug", "backend": "zeroclaw"}}),
        json!({"type": "tool.proposed", "run_seq": 2, "store_seq": 2,
            "payload": {"tool_call_id": "t1", "tool_name": "edit_file",
                "raw_input": {"path": "src/receipts/dedupe.ts",
                    "old_string": "for (const r of list) keep.set(r.vendor, r);",
                    "new_string": "for (const r of sorted) keep.set(r.vendor, r);"}}}),
        json!({"type": "tool.executed", "run_seq": 3, "store_seq": 3,
            "payload": {"tool_call_id": "t1", "tool_name": "edit_file",
                "receipt": {"receipt_id": "receipt-t1", "kind": "execution",
                    "outcome": "executed", "approval_id": null, "tool_call_id": "t1",
                    "source_form": "embedded"}}}),
    ];
    let run = detail(
        run_summary("run-12", "completed", true, "Fix the dedupe bug"),
        events,
    );
    app.screen = Screen::Coding;
    app.work.diff_run = Some("run-12".into());
    app.work.details.insert("run-12".into(), run);
    let full = text(&ui::render(&app, 120, 40));
    for label in [
        "Tool cards · state order",
        "edit_file",
        "done",
        "Diff · record-derived (no S1.11 artifact)",
        "No diff artifact recorded",
        "src/receipts/dedupe.ts",
        "+ ",
        "- ",
    ] {
        assert!(full.contains(label), "missing {label:?}\n{full}");
    }
    let compact = text(&ui::render(&app, 80, 24));
    for label in ["Diff", "S1.11", "src/receipts/dedupe.ts"] {
        assert!(compact.contains(label), "missing {label:?}\n{compact}");
    }
    assert!(!compact.contains("THIS CHAT"));
}

#[test]
fn minimum_size_notice_still_covers_the_new_screens() {
    let mut app = base_app();
    app.screen = Screen::Activity;
    let small = text(&ui::render(&app, 79, 23));
    assert!(small.contains("Hutch needs at least 80 by 24 cells"));
    assert!(!small.contains("Activity ·"));
}
