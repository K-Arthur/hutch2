use crate::json::Json;
use crate::policy::Approval;
use crate::store::{EventType, RecordDraft, Source, Store, payload};
use crate::time::now_rfc3339;

use super::records::{self, field};

pub(super) fn record_skill_write(
    store: &Store,
    approval: &Approval,
    proposed: &Json,
    tool_name: &str,
    target: &str,
    change: &str,
) {
    let now = now_rfc3339();
    let call_id = format!("proposal-write-{}", approval.id);
    let render = field(proposed, "render").unwrap_or_default();
    let raw_input = Json::object(vec![
        ("proposal_id", Json::from(field(proposed, "proposal_id"))),
        ("approval_id", Json::string(&approval.id)),
        ("target", Json::string(target)),
        ("change", Json::string(change)),
        ("diff", Json::string(render.clone())),
    ]);
    let proposed_payload = payload::tool_proposed(&payload::ToolProposed {
        tool_call_id: &call_id,
        tool_name,
        raw_input,
        status: "completed",
        approval_id: Some(&approval.id),
        proposed_at: &now,
    });
    append_if_ok(
        store,
        approval,
        EventType::ToolProposed,
        proposed_payload,
        &now,
    );
    let executed_payload = executed_payload(approval, &call_id, tool_name, target, render, &now);
    append_if_ok(
        store,
        approval,
        EventType::ToolExecuted,
        executed_payload,
        &now,
    );
}

fn executed_payload(
    approval: &Approval,
    call_id: &str,
    tool_name: &str,
    target: &str,
    render: String,
    now: &str,
) -> Json {
    let receipt = payload::Receipt {
        receipt_id: format!("receipt-{call_id}"),
        kind: "execution".to_string(),
        tool_call_id: call_id.to_string(),
        approval_id: Some(approval.id.clone()),
        outcome: "executed".to_string(),
        command: None,
        target: Some(target.to_string()),
        output: Some(render.clone()),
        output_truncated: false,
        recorded_at: now.to_string(),
        source_form: "embedded".to_string(),
    };
    payload::tool_executed(&payload::ToolExecuted {
        tool_call_id: call_id.to_string(),
        tool_name: tool_name.to_string(),
        status: "completed".to_string(),
        started_at: now.to_string(),
        ended_at: now.to_string(),
        output: Some(render),
        output_truncated: false,
        receipt,
    })
}

fn append_if_ok(store: &Store, approval: &Approval, event: EventType, body: Json, now: &str) {
    let mut draft = RecordDraft::new(
        event,
        &approval.run_id,
        now,
        Source::hutch(records::SOURCE),
        body,
    );
    if let Some(session) = &approval.session_id {
        draft = draft.with_session(session.clone());
    }
    if let Err(error) = store.append(draft) {
        eprintln!("hutch proposals: cannot record skill write event: {error}");
    }
}
