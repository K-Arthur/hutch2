use std::sync::Arc;

use hutch_policy::Decision;

use crate::json::Json;
use crate::policy::{ApprovalState, GateOutcome, bridge};

use super::{Shared, acp, lock, send_line};

pub(crate) fn handle_permission(shared: &Arc<Shared>, id: Json, params: Json) {
    if let Err(error) = respond(shared, &id, params) {
        shared
            .log
            .line("supervisor", &format!("policy interception: {error}"));
        send_line(shared, acp::error_response(&id, -32000, &error));
    }
}

fn respond(shared: &Arc<Shared>, id: &Json, params: Json) -> Result<(), String> {
    let permission = bridge::parse_permission(&params)
        .map_err(|error| format!("cannot read the permission request: {error}"))?;
    let run_id = run_for(shared, permission.session_id.as_deref())?;
    let now = crate::time::now_rfc3339();
    let decision = match shared.policy.evaluate(&permission, &run_id, &now)? {
        GateOutcome::Immediate(decision) => decision.decision,
        GateOutcome::Parked { decision, approval } => {
            let ttl = decision
                .approval
                .as_ref()
                .map(|approval| approval.park_ttl_seconds)
                .unwrap_or(30);
            let decided = shared
                .policy
                .wait_for(&approval.id, ttl, &shared.shutdown)?;
            shared.log.line(
                "supervisor",
                &format!("approval {} is {}", approval.id, decided.state.as_str()),
            );
            if decided.state == ApprovalState::Approved {
                Decision::Allow
            } else {
                Decision::Deny
            }
        }
    };
    let response =
        bridge::acp_response(decision, &permission.option_ids, &permission.option_kinds)?;
    send_line(shared, acp::response(id, response));
    Ok(())
}

fn run_for(shared: &Arc<Shared>, session_id: Option<&str>) -> Result<String, String> {
    let state = lock(&shared.inner);
    if let Some(session) = session_id
        && let Some(run) = state
            .runs
            .iter()
            .rev()
            .find(|run| run.session_id.as_deref() == Some(session) && !run.state.is_terminal())
    {
        return Ok(run.run_id.clone());
    }
    state
        .active_run()
        .map(|run| run.run_id.clone())
        .ok_or_else(|| "no active run matches the permission request".to_string())
}
