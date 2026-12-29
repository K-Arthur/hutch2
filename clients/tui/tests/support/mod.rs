#![allow(dead_code)]

use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::cell::CellBuffer;
use hutch_tui::model::{
    BotModel, Caps, CapsView, Cost, DaemonStatus, RunDetail, RunSummary, SpendSummary,
};
use hutch_tui::work::approval::ApprovalView;
use hutch_tui::work::rules::{RuleScope, StandingRule};
pub mod abc;
pub mod fixtures;
pub mod send;
pub mod t3;
pub mod t4;
pub mod t5;
pub mod t5_data;

use serde_json::{Value, json};

pub fn base_app() -> App {
    let mut app = App::new(true);
    app.channel_connected = true;
    app.status = Some(DaemonStatus {
        state: "running".into(),
        word: "Hutch is running".into(),
        detail: "ready".into(),
        intended: "running".into(),
        pid: Some(1234),
        failure: None,
        log_path: "/tmp/hutch-tui-test-engine.log".into(),
        restart_count: 0,
    });
    app.main_bot = Some(hutch_tui::model::BotView {
        id: "default".into(),
        configured: true,
        name: "Hutch".into(),
        workspace: Some("~/notes-archive".into()),
        model: Some(BotModel {
            provider: Some("openrouter".into()),
            model: Some("deepseek-v4-flash".into()),
            zdr: false,
            persistent: false,
        }),
        ..Default::default()
    });
    app.bots = app.main_bot.clone().into_iter().collect();
    app.caps = Some(CapsView {
        available: true,
        unavailable_reason: None,
        caps: Caps {
            per_run_usd: Some(0.5),
            per_day_usd: Some(2.0),
            ..Caps::default()
        },
    });
    app.spend = Some(SpendSummary {
        today_usd: Some(0.31),
        today_unknown: false,
        day_cap_usd: Some(2.0),
        cost_records: 2,
        unpriced_records: 0,
    });
    app.focus = Focus::Composer;
    app.work.batch_setting = true;
    app
}

#[allow(clippy::too_many_arguments)]
pub fn approval(
    id: &str,
    run_id: &str,
    class: &str,
    tool: &str,
    target: &str,
    options: &[&str],
    expires_at: &str,
    decision_id: &str,
) -> ApprovalView {
    let options: Vec<Value> = options
        .iter()
        .map(|decision| json!({"decision": decision, "label": decision}))
        .collect();
    serde_json::from_value(json!({
        "id": id,
        "run_id": run_id,
        "state": "pending",
        "action": {"class": class, "tool": tool},
        "target": {"kind": "path", "value": target},
        "command": null,
        "summary": target,
        "summary_truncated": false,
        "cost_so_far": {"known": true, "amount_usd": 0.0031, "basis": "hutch_computed"},
        "source": {"backend": "zeroclaw", "source_approval_id": format!("src-{id}"),
            "correlated_tool_call_id": null, "correlation": "sequence"},
        "options": options,
        "requested_at": "2026-12-15T12:00:00.000Z",
        "expires_at": expires_at,
        "policy_reason": "park_new_consequential_action",
        "decision_id": decision_id
    }))
    .expect("approval fixture")
}

pub fn policy_event(run_seq: u64, store_seq: u64, approval_id: &str, decision_id: &str) -> Value {
    json!({
        "type": "policy.decision",
        "run_seq": run_seq,
        "store_seq": store_seq,
        "occurred_at": "2026-12-15T12:00:00.000Z",
        "source": {"kind": "hutch", "ref": "policy"},
        "payload": {
            "approval_id": approval_id,
            "decision": {
                "decision_id": decision_id,
                "decision": "park",
                "reason_code": "park_new_consequential_action",
                "explanation": "this action needs a person",
                "matched_rule": {"kind": "permission_profile", "id": "default"}
            }
        }
    })
}

pub fn approval_event(run_seq: u64, store_seq: u64, view: &ApprovalView) -> Value {
    let options: Vec<Value> = view
        .options
        .iter()
        .map(|option| Value::String(option.decision.clone()))
        .collect();
    json!({
        "type": "approval.requested",
        "run_seq": run_seq,
        "store_seq": store_seq,
        "occurred_at": "2026-12-15T12:00:01.000Z",
        "source": {"kind": "hutch", "ref": "policy"},
        "payload": {
            "approval_id": view.id,
            "source_approval_id": view.source.source_approval_id,
            "correlated_tool_call_id": null,
            "action": {"class": view.action.class, "tool": view.action.tool},
            "target": {"kind": view.target.kind, "value": view.target.value},
            "command": null,
            "summary": view.summary,
            "summary_truncated": false,
            "cost_so_far": {"known": true, "amount_usd": 0.0031, "basis": "hutch_computed"},
            "options": options,
            "expires_at": view.expires_at,
            "requested_at": view.requested_at,
            "policy_reason": "park_new_consequential_action",
            "decision_id": view.decision_id
        }
    })
}

pub fn tool_proposed_event(
    run_seq: u64,
    store_seq: u64,
    tool_call_id: &str,
    tool: &str,
    path: &str,
) -> Value {
    json!({
        "type": "tool.proposed",
        "run_seq": run_seq,
        "store_seq": store_seq,
        "occurred_at": "2026-12-15T12:00:02.000Z",
        "source": {"kind": "acp", "ref": "acp"},
        "payload": {
            "tool_call_id": tool_call_id,
            "tool_name": tool,
            "raw_input": {"path": path, "content": "one\ntwo"},
            "status": "pending",
            "approval_id": null
        }
    })
}

pub fn executed_event(
    run_seq: u64,
    store_seq: u64,
    tool_call_id: &str,
    tool: &str,
    receipt_id: &str,
    approval_id: &str,
) -> Value {
    json!({
        "type": "tool.executed",
        "run_seq": run_seq,
        "store_seq": store_seq,
        "occurred_at": "2026-12-15T12:00:03.000Z",
        "source": {"kind": "acp", "ref": "acp"},
        "payload": {
            "tool_call_id": tool_call_id,
            "tool_name": tool,
            "status": "completed",
            "result": {"output": "ok", "truncated": false},
            "receipt": {
                "receipt_id": receipt_id,
                "kind": "execution",
                "tool_call_id": tool_call_id,
                "approval_id": approval_id,
                "outcome": "executed",
                "command": null,
                "target": "notes.txt",
                "output": "ok",
                "output_truncated": false,
                "recorded_at": "2026-12-15T12:00:03.000Z",
                "source_form": "embedded"
            }
        }
    })
}

pub fn budget_event(run_seq: u64, store_seq: u64, amount: Option<f64>, unpriced: u64) -> Value {
    json!({
        "type": "budget.tick",
        "run_seq": run_seq,
        "store_seq": store_seq,
        "occurred_at": "2026-12-15T12:00:04.000Z",
        "source": {"kind": "provider", "ref": "openrouter"},
        "payload": {
            "cost": {
                "computed_usd": amount,
                "priced_tokens": if unpriced == 0 { 10 } else { 0 },
                "unpriced_tokens": unpriced,
                "pricing_available": amount.is_some(),
                "basis": "hutch_computed"
            },
            "run_total_usd": amount,
            "session_total_usd": amount
        }
    })
}

pub fn run_summary(id: &str, state: &str, terminal: bool, prompt: &str) -> RunSummary {
    RunSummary {
        id: id.into(),
        bot_id: "default".into(),
        state: state.into(),
        terminal,
        prompt: prompt.into(),
        model: Some("deepseek-v4-flash".into()),
        provider: Some("openrouter".into()),
        created_at: "2026-12-15T12:00:00.000Z".into(),
        started_at: Some("2026-12-15T12:00:00.000Z".into()),
        ended_at: terminal.then(|| "2026-12-15T12:00:05.000Z".into()),
        stop_reason: terminal.then(|| "end_turn".into()),
        cost: Cost {
            known: true,
            amount_usd: Some(0.0042),
            basis: Some("hutch_computed".into()),
        },
        event_cursor: 9,
        ..RunSummary::default()
    }
}

pub fn detail(run: RunSummary, events: Vec<Value>) -> RunDetail {
    let tool_calls = tool_calls_from(&events);
    RunDetail {
        run,
        events,
        tool_calls,
        ..RunDetail::default()
    }
}

fn tool_calls_from(events: &[Value]) -> Vec<hutch_tui::model::ToolCallJoin> {
    events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some("tool.proposed"))
        .map(|event| tool_call_join(event, events))
        .collect()
}

fn tool_call_join(event: &Value, events: &[Value]) -> hutch_tui::model::ToolCallJoin {
    let payload = event.get("payload").unwrap_or(&Value::Null);
    let tool_call_id = payload
        .get("tool_call_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let executed = events.iter().find(|other| {
        other.get("type").and_then(Value::as_str) == Some("tool.executed")
            && other
                .pointer("/payload/tool_call_id")
                .and_then(Value::as_str)
                == Some(tool_call_id.as_str())
    });
    hutch_tui::model::ToolCallJoin {
        tool_call_id,
        tool_name: payload
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("tool")
            .to_string(),
        proposed_run_seq: event.get("run_seq").and_then(Value::as_u64).unwrap_or(0) as u32,
        approval: approval_join(events),
        receipt: executed.and_then(receipt_join),
    }
}

fn receipt_join(event: &Value) -> Option<hutch_tui::model::ReceiptJoin> {
    let receipt = event.pointer("/payload/receipt")?;
    Some(hutch_tui::model::ReceiptJoin {
        receipt_id: receipt.get("receipt_id")?.as_str()?.to_string(),
        kind: receipt.get("kind")?.as_str()?.to_string(),
        source_form: receipt.get("source_form")?.as_str()?.to_string(),
        outcome: receipt.get("outcome")?.as_str()?.to_string(),
        approval_id: receipt
            .get("approval_id")
            .and_then(Value::as_str)
            .map(str::to_string),
        run_seq: event.get("run_seq")?.as_u64()? as u32,
    })
}

fn approval_join(events: &[Value]) -> Option<hutch_tui::model::ApprovalJoin> {
    let event = events
        .iter()
        .find(|other| other.get("type").and_then(Value::as_str) == Some("approval.requested"))?;
    Some(hutch_tui::model::ApprovalJoin {
        approval_id: event
            .pointer("/payload/approval_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        source_approval_id: event
            .pointer("/payload/source_approval_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        requested_run_seq: event.get("run_seq").and_then(Value::as_u64).unwrap_or(0) as u32,
        decision: None,
        option_id: None,
        decided_by: None,
        decided_run_seq: None,
        correlation: "sequence".into(),
    })
}

pub fn set_chat_run(app: &mut App, detail: RunDetail, approvals: Vec<ApprovalView>) {
    app.screen = Screen::Chat;
    app.focus = Focus::Composer;
    app.current_run = Some(detail.run.clone());
    app.chat_prompt = detail.run.prompt.clone();
    app.detail = Some(detail.clone());
    app.records = detail.events.clone();
    app.tool_calls = detail.tool_calls.clone();
    app.work.approvals = approvals;
    app.work.approvals_loaded = true;
    app.work.details.insert(detail.run.id.clone(), detail);
}

pub fn rule(id: &str, class: &str, scope: &str, used: u32) -> StandingRule {
    StandingRule {
        id: id.into(),
        action_class: class.into(),
        scope: RuleScope {
            kind: "path".into(),
            value: scope.into(),
        },
        state: "active".into(),
        expires_at: "2026-12-22T12:00:00.000Z".into(),
        max_uses: 100,
        uses_used: used,
        created_at: "2026-12-15T09:00:00.000Z".into(),
        updated_at: "2026-12-15T09:00:00.000Z".into(),
        revoked_at: None,
        send_exception: None,
    }
}

pub fn text(buffer: &CellBuffer) -> String {
    buffer.lines().join("\n")
}

pub fn approval_index(app: &App, approval_id: &str) -> usize {
    app.timeline()
        .iter()
        .position(|item| match &item.kind {
            hutch_tui::transcript::ItemKind::Approval(id) => id == approval_id,
            hutch_tui::transcript::ItemKind::Batch(ids) => ids.iter().any(|id| id == approval_id),
            _ => false,
        })
        .expect("approval item")
}

pub fn batch_index(app: &App) -> usize {
    app.timeline()
        .iter()
        .position(|item| matches!(item.kind, hutch_tui::transcript::ItemKind::Batch(_)))
        .expect("batch item")
}
