mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::model::{ApprovalJoin, Cost, ReceiptJoin, RunDetail, RunSummary, ToolCallJoin};
use hutch_tui::transcript::ItemKind;
use hutch_tui::ui;
use serde_json::{Value, json};
use support::t3::*;
use support::*;

const TOOL_SPECS: [(&str, &str, Option<&str>, &str); 6] = [
    ("t-read-1", "file.read.alpha", Some("executed"), "done"),
    ("t-read-2", "file.read.beta", Some("executed"), "done"),
    ("t-write-1", "file.write.gamma", Some("executed"), "done"),
    ("t-fail", "shell.fail", Some("failed"), "failed"),
    ("t-park", "file.write.parked", None, "parked"),
    ("t-run", "net.fetch.running", None, "running"),
];

fn build_tool_data() -> (Vec<Value>, Vec<ToolCallJoin>) {
    let mut events: Vec<Value> = Vec::new();
    let mut joins: Vec<ToolCallJoin> = Vec::new();
    let mut seq = 1u64;
    for (id, name, outcome, kind) in TOOL_SPECS {
        events.push(json!({
            "type": "tool.proposed", "run_seq": seq, "store_seq": seq,
            "occurred_at": "2026-12-15T12:00:01.000Z",
            "payload": {"tool_call_id": id, "tool_name": name,
                "raw_input": {"path": format!("{id}.txt")}}
        }));
        let proposed_seq = seq;
        seq += 1;
        let receipt = outcome.map(|outcome| {
            events.push(json!({
                "type": "tool.executed", "run_seq": seq, "store_seq": seq,
                "occurred_at": "2026-12-15T12:00:01.500Z",
                "payload": {"tool_call_id": id, "tool_name": name,
                    "receipt": {"receipt_id": format!("receipt-{id}"), "kind": "execution",
                        "tool_call_id": id, "approval_id": null, "outcome": outcome,
                        "source_form": "embedded"}}
            }));
            let receipt_seq = seq;
            seq += 1;
            ReceiptJoin {
                receipt_id: format!("receipt-{id}"),
                kind: "execution".into(),
                source_form: "embedded".into(),
                outcome: outcome.into(),
                approval_id: None,
                run_seq: receipt_seq as u32,
            }
        });
        joins.push(ToolCallJoin {
            tool_call_id: id.into(),
            tool_name: name.into(),
            proposed_run_seq: proposed_seq as u32,
            approval: (kind == "parked").then(|| ApprovalJoin {
                approval_id: "a-parked".into(),
                source_approval_id: "src-a-parked".into(),
                requested_run_seq: proposed_seq as u32,
                decision: None,
                option_id: None,
                decided_by: None,
                decided_run_seq: None,
                correlation: "sequence".into(),
            }),
            receipt,
        });
    }
    events.push(json!({
        "type": "unmapped", "run_seq": seq, "store_seq": seq, "record_kind": "unmapped",
        "occurred_at": "2026-12-15T12:00:01.800Z",
        "raw": {"params": {"update": {"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "First paragraph alpha with enough words to fill the compact single line completely.\nSecond paragraph beta with hidden-marker-omega."}}}}
    }));
    (events, joins)
}

fn long_run_summary(state: &str) -> RunSummary {
    let terminal = state != "waiting_approval";
    RunSummary {
        id: "run-long".into(),
        bot_id: "default".into(),
        state: state.into(),
        terminal,
        prompt: "Run the long multi-step task".into(),
        model: Some("deepseek-v4-flash".into()),
        provider: Some("openrouter".into()),
        created_at: "2026-12-15T12:00:00.000Z".into(),
        started_at: Some("2026-12-15T12:00:00.000Z".into()),
        ended_at: terminal.then(|| "2026-12-15T12:00:02.500Z".into()),
        pending_approval_id: (!terminal).then(|| "a-parked".to_string()),
        cost: Cost {
            known: true,
            amount_usd: Some(0.0123),
            basis: Some("hutch_computed".into()),
        },
        ..RunSummary::default()
    }
}

fn long_run(state: &str) -> (App, usize) {
    let mut app = t3_app();
    app.set_viewport(80, 24);
    app.screen = Screen::Chat;
    app.active_chat_id = "main".into();
    app.focus = Focus::Composer;
    app.chat_prompt = "Run the long multi-step task".into();
    let run = long_run_summary(state);
    app.current_run = Some(run.clone());
    let (events, joins) = build_tool_data();
    app.records = events.clone();
    app.tool_calls = joins;
    app.work.approvals = vec![approval(
        "a-parked",
        "run-long",
        "write",
        "write_file",
        "parked-notes.txt",
        &["approve_once", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-parked",
    )];
    app.work.approvals_loaded = true;
    app.work.details.insert(
        "run-long".into(),
        RunDetail {
            run,
            events,
            ..Default::default()
        },
    );
    let group_key = app
        .timeline()
        .iter()
        .position(
            |item| matches!(&item.kind, ItemKind::Tool(tool) if tool.name == "file.read.alpha"),
        )
        .expect("first done tool");
    (app, group_key)
}

fn line_with(full: &str, needle: &str) -> String {
    full.lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("missing line with {needle:?}\n{full}"))
        .to_string()
}

fn tool_index(app: &App, name: &str) -> usize {
    app.timeline()
        .iter()
        .position(|item| matches!(&item.kind, ItemKind::Tool(tool) if tool.name == name))
        .unwrap_or_else(|| panic!("tool {name} missing"))
}

fn focus(app: &mut App, index: usize) {
    app.focus = Focus::Stream;
    app.stream_focus = Some(index);
}

fn assert_base_frame(app: &App) {
    let buffer = ui::render(app, 80, 24);
    assert_eq!((buffer.width, buffer.height), (80, 24));
    let base = text(&buffer);
    let status = buffer.lines()[0].clone();
    assert!(
        status.contains("Hutch") && status.contains("waiting on you"),
        "{status}"
    );
    assert!(
        base.contains("type ahead") || base.contains("Ask Hutch"),
        "{base}"
    );
    assert!(base.contains("enter") && base.contains("send"), "{base}");
    for line in buffer.lines() {
        assert_eq!(line.chars().count(), 80, "{line}");
    }
    assert_eq!(buffer.lines().len(), 24);
}

fn assert_group_line(app: &mut App, group_key: usize) {
    focus(app, group_key);
    let grouped = text(&ui::render(app, 80, 24));
    let group = line_with(&grouped, " tools ");
    assert!(group.contains("3 tools"), "{group}");
    assert!(group.contains("read") && group.contains("write"), "{group}");
    assert!(group.contains("run $0.0123"), "{group}");
    assert!(group.contains("duration"), "{group}");
    assert!(group.contains("enter") && group.contains("show"), "{group}");
    assert!(!group.contains("shell.fail"), "{group}");
    assert!(!group.contains("parked-notes.txt"), "{group}");
    assert!(!group.contains("WAITING ON YOU"), "{group}");
}

fn assert_unfolded_cards(app: &mut App) {
    let fail_index = tool_index(app, "shell.fail");
    focus(app, fail_index);
    let failed = text(&ui::render(app, 80, 24));
    assert!(
        failed.contains("shell.fail") && failed.contains("failed"),
        "{failed}"
    );
    assert!(
        failed.contains("type ahead") || failed.contains("Ask Hutch"),
        "{failed}"
    );
    let parked_index = tool_index(app, "file.write.parked");
    focus(app, parked_index);
    let parked = text(&ui::render(app, 80, 24));
    assert!(parked.contains("file.write.parked"), "{parked}");
    assert!(parked.contains("parked waiting on you"), "{parked}");
    let approval_index = app
        .timeline()
        .iter()
        .position(|item| matches!(item.kind, ItemKind::Approval(_)))
        .expect("approval item");
    focus(app, approval_index);
    let approval_frame = text(&ui::render(app, 80, 24));
    assert!(
        approval_frame.contains("WAITING ON YOU"),
        "{approval_frame}"
    );
    assert!(
        approval_frame.contains("Write parked-notes.txt"),
        "{approval_frame}"
    );
    assert!(approval_frame.contains("type ahead") || approval_frame.contains("Ask Hutch"));
}

#[test]
fn compact_long_run_folds_done_steps_and_keeps_failure_parked_approval_and_chrome() {
    let (mut app, group_key) = long_run("waiting_approval");
    assert_base_frame(&app);
    assert_group_line(&mut app, group_key);
    assert_unfolded_cards(&mut app);
}

#[test]
fn compact_group_enter_opens_and_folds_and_messages_expand_one_enter_away() {
    let (mut app, group_key) = long_run("waiting_approval");
    let collapsed = text(&ui::render(&app, 80, 24));
    assert!(!collapsed.contains("file.read.alpha"), "{collapsed}");
    assert!(!collapsed.contains("file.write.gamma"), "{collapsed}");
    assert!(!collapsed.contains("hidden-marker-omega"), "{collapsed}");

    app.focus = Focus::Stream;
    app.stream_focus = Some(group_key);
    press(&mut app, KeyCode::Enter);
    let expanded = text(&ui::render(&app, 80, 24));
    assert!(expanded.contains("file.read.alpha"), "{expanded}");
    assert!(expanded.contains("file.read.beta"), "{expanded}");
    assert!(expanded.contains("file.write.gamma"), "{expanded}");
    assert!(
        expanded.contains("type ahead") || expanded.contains("Ask Hutch"),
        "{expanded}"
    );
    assert!(expanded.contains("Hutch"), "{expanded}");
    press(&mut app, KeyCode::Enter);
    let folded = text(&ui::render(&app, 80, 24));
    assert!(!folded.contains("file.read.alpha"), "{folded}");
    assert!(folded.contains("3 tools"), "{folded}");

    let assistant = app
        .timeline()
        .iter()
        .position(|item| matches!(item.kind, ItemKind::Assistant(_)))
        .expect("assistant message");
    app.stream_focus = Some(assistant);
    press(&mut app, KeyCode::Enter);
    let message_open = text(&ui::render(&app, 80, 24));
    assert!(
        message_open.contains("hidden-marker-omega"),
        "{message_open}"
    );
    press(&mut app, KeyCode::Enter);
    let message_folded = text(&ui::render(&app, 80, 24));
    assert!(
        !message_folded.contains("hidden-marker-omega"),
        "{message_folded}"
    );
}

#[test]
fn compact_finished_run_shows_cost_and_duration_and_full_density_does_not_fold() {
    let (mut app, group_key) = long_run("completed");
    focus(&mut app, group_key);
    let compact = text(&ui::render(&app, 80, 24));
    let group = line_with(&compact, " tools ");
    assert!(group.contains("run $0.0123"), "{group}");
    assert!(group.contains("duration 2.5s"), "{group}");

    app.set_viewport(120, 40);
    app.focus = Focus::Composer;
    app.stream_focus = None;
    let full = text(&ui::render(&app, 120, 40));
    assert!(!full.contains(" tools "), "{full}");
    for name in [
        "file.read.alpha",
        "file.read.beta",
        "file.write.gamma",
        "shell.fail",
        "file.write.parked",
    ] {
        let index = tool_index(&app, name);
        focus(&mut app, index);
        let focused = text(&ui::render(&app, 120, 40));
        assert!(focused.contains(name), "missing {name:?}\n{focused}");
    }
}

#[test]
fn live_run_folds_finished_steps_when_next_step_starts_and_running_card_stays() {
    let mut app = t3_app();
    app.set_viewport(80, 24);
    app.screen = Screen::Chat;
    app.chat_prompt = "Live run".into();
    app.current_run = Some(run_summary("run-live", "running", false, "Live run"));
    app.records = vec![
        json!({"type": "tool.proposed", "run_seq": 1, "store_seq": 1,
            "payload": {"tool_call_id": "a", "tool_name": "file.read.alpha", "raw_input": {"path": "a"}}}),
        json!({"type": "tool.proposed", "run_seq": 2, "store_seq": 2,
            "payload": {"tool_call_id": "b", "tool_name": "shell.running", "raw_input": {"path": "b"}}}),
    ];
    app.tool_calls = vec![
        ToolCallJoin {
            tool_call_id: "a".into(),
            tool_name: "file.read.alpha".into(),
            proposed_run_seq: 1,
            approval: None,
            receipt: Some(ReceiptJoin {
                receipt_id: "r-a".into(),
                kind: "execution".into(),
                source_form: "embedded".into(),
                outcome: "executed".into(),
                approval_id: None,
                run_seq: 2,
            }),
        },
        ToolCallJoin {
            tool_call_id: "b".into(),
            tool_name: "shell.running".into(),
            proposed_run_seq: 2,
            approval: None,
            receipt: None,
        },
    ];
    let full = text(&ui::render(&app, 80, 24));
    let group = line_with(&full, "1 tool");
    assert!(group.contains("1 tool"), "{group}");
    assert!(!group.contains("shell.running"), "{group}");
    assert!(full.contains("shell.running"), "{full}");
    assert!(full.contains("running"), "{full}");
}
