use std::time::{SystemTime, UNIX_EPOCH};

use hutch_daemon::json::Json;

use crate::harness::{Harness, cron_schedule};
use crate::helpers::{
    count_type, cron_at, event_status, format_epoch, get_json, lines, store_records,
    wait_run_state, write_schedule,
};
use crate::verify::{verify_audit_line, verify_line};

const WRITE_ACP: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

session = None
pending = None
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    method = message.get("method")
    request_id = message.get("id")
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        sid = message.get("params", {}).get("sessionId", session)
        raw = {"tool": "write_file", "path": "notes.txt"}
        summary = "path: notes.txt"
        pending = {"sid": sid, "prompt_id": request_id, "perm_id": "perm-1"}
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": sid, "update": {"sessionUpdate": "tool_call",
            "toolCallId": "call-1", "name": "write_file", "title": "Action",
            "rawInput": raw, "status": "pending", "kind": "edit",
            "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
        emit({"jsonrpc": "2.0", "id": "perm-1", "method": "session/request_permission",
              "params": {"sessionId": sid,
              "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"},
                          {"optionId": "reject-once"}],
              "toolCall": {"toolCallId": "approval-1", "name": "write_file",
              "title": "Action", "kind": "edit", "status": "pending",
              "rawInput": raw,
              "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
    elif method is None and pending and request_id == pending["perm_id"]:
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": pending["sid"], "update": {"sessionUpdate": "tool_call_update",
            "toolCallId": "call-1", "status": "completed",
            "name": "write_file", "rawOutput": "ok"}}})
        emit({"jsonrpc": "2.0", "id": pending["prompt_id"], "result": {
            "sessionId": pending["sid"], "stopReason": "end_turn", "content": "done"}})
        pending = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;

#[test]
fn waiting_approval_in_the_brief_comes_from_the_real_queue_and_links_to_s24() {
    let harness = Harness::new("watchers-approvals-brief", WRITE_ACP, 3_600);
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let brief_epoch = ((now_secs / 60) + 2) * 60;
    let arm_epoch = brief_epoch - 1_800;
    let run_epoch = brief_epoch - 600;
    harness.write_bot(
        "alpha",
        cron_schedule(
            &cron_at(run_epoch, "America/Vancouver"),
            "America/Vancouver",
        ),
        vec![],
        "write the notes file",
    );
    write_schedule(&harness, "digest", brief_epoch);
    write_schedule(&harness, "brief", brief_epoch);
    harness.tick(&format_epoch(arm_epoch));
    let fired = harness.tick(&format_epoch(run_epoch));
    assert_eq!(event_status(&fired, "schedule"), Some("fired"));
    let run = wait_run_state(&harness, "waiting_approval");
    let approval = pending_approval(&harness);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    assert_s24_reads_queue(&harness, &run.run.run_id, &approval);
    let brief_tick = harness.tick(&format_epoch(brief_epoch));
    assert_eq!(event_status(&brief_tick, "brief"), Some("produced"));
    let (status, brief) = get_json(&harness, "/v1/brief");
    assert_eq!(status, 200, "{brief}");
    assert_brief_approval(&harness, &brief, &run.run.run_id, &approval_id);
    let after = pending_approval(&harness);
    assert_eq!(
        after, approval,
        "S2.4 reads the approval unchanged after the brief"
    );
    let records = store_records(&harness);
    assert_eq!(count_type(&records, "budget.tick"), 0);
    assert_eq!(count_type(&records, "run.started"), 1);
    assert!(crate::helpers::records_with(&harness, "hutch:watcher", "watch diff").is_empty());
}

fn pending_approval(harness: &Harness) -> Json {
    let (status, approvals) = get_json(harness, "/v1/approvals");
    assert_eq!(status, 200);
    approvals
        .as_array()
        .expect("approvals")
        .iter()
        .find(|item| item.get("state").and_then(Json::as_str) == Some("pending"))
        .cloned()
        .expect("pending approval")
}

fn assert_s24_reads_queue(harness: &Harness, run_id: &str, approval: &Json) {
    assert_eq!(
        approval
            .get("action")
            .and_then(|action| action.get("class"))
            .and_then(Json::as_str),
        Some("write")
    );
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_new_consequential_action")
    );
    assert!(approval.get("decision_id").and_then(Json::as_str).is_some());
    assert!(
        approval
            .get("requested_at")
            .and_then(Json::as_str)
            .is_some()
    );
    assert!(approval.get("expires_at").and_then(Json::as_str).is_some());
    let (status, detail) = get_json(harness, &format!("/v1/runs/{run_id}/detail"));
    assert_eq!(status, 200);
    let events = detail
        .get("events")
        .and_then(Json::as_array)
        .expect("events");
    assert!(
        events.iter().any(|event| {
            event.get("type").and_then(Json::as_str) == Some("approval.requested")
        })
    );
    let reason = events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("policy.decision"))
        .and_then(|event| event.get("payload"))
        .and_then(|payload| payload.get("decision"))
        .and_then(|decision| decision.get("reason_code"))
        .and_then(Json::as_str)
        .expect("policy reason");
    assert_eq!(reason, "park_new_consequential_action");
    let excluded = matches!(
        reason,
        "park_cost_unknown" | "park_policy_unavailable" | "park_intent_mismatch"
    );
    let low_risk = matches!(
        approval
            .get("action")
            .and_then(|action| action.get("class"))
            .and_then(Json::as_str),
        Some("read" | "write" | "network")
    );
    assert!(low_risk && !excluded, "S2.4 batching conditions hold");
}

fn assert_brief_approval(harness: &Harness, brief: &Json, run_id: &str, approval_id: &str) {
    assert_eq!(brief.get("no_changes").and_then(Json::as_bool), Some(false));
    let waiting = lines(brief, "waiting_approvals");
    assert_eq!(waiting.len(), 1);
    let line = &waiting[0];
    verify_line(harness, line, &store_records(harness));
    let source = line.get("source").expect("source");
    assert_eq!(source.get("id").and_then(Json::as_str), Some(approval_id));
    assert_eq!(source.get("run_id").and_then(Json::as_str), Some(run_id));
    assert_eq!(
        source.get("href").and_then(Json::as_str),
        Some(format!("#/approvals?approval={approval_id}").as_str())
    );
    assert_eq!(
        source.get("action_class").and_then(Json::as_str),
        Some("write")
    );
    assert_eq!(
        source.get("policy_reason").and_then(Json::as_str),
        Some("park_new_consequential_action")
    );
    let ids = brief
        .get("approval_ids")
        .and_then(Json::as_array)
        .expect("approval ids");
    assert!(ids.iter().any(|value| value.as_str() == Some(approval_id)));
    let priorities = lines(brief, "priorities");
    assert!(
        priorities.iter().any(|priority| {
            priority.get("ref").and_then(Json::as_str)
                == Some(format!("approval:{approval_id}").as_str())
        }),
        "waiting approval appears in priorities"
    );
    let records = store_records(harness);
    for line in lines(brief, "priorities")
        .iter()
        .chain(lines(brief, "overnight_changes"))
        .chain(waiting)
    {
        verify_line(harness, line, &records);
    }
    verify_audit_line(brief.get("standing_rules").expect("audit"), &records);
}
