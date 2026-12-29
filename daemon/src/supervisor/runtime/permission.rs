use std::sync::Arc;

use hutch_policy::Decision;

use crate::json::Json;
use crate::policy::{ApprovalState, GateOutcome, bridge};

use super::{Shared, acp, lock, send_line};

pub(crate) fn handle_permission(shared: &Arc<Shared>, id: Json, params: Json) {
    if let Err(error) = respond(shared, &id, &params) {
        record_refusal(shared, &params, &error);
        shared
            .log
            .line("supervisor", &format!("policy interception: {error}"));
        send_line(shared, acp::error_response(&id, -32000, &error));
    }
}

/// Persist a bounded refusal when an ACP permission request cannot be parsed.
/// The raw arguments are deliberately omitted; they may contain secrets and
/// the request never reached policy or an approval card.
fn record_refusal(shared: &Arc<Shared>, params: &Json, error: &str) {
    let raw = Json::object(vec![
        ("event", Json::string("permission_refused")),
        ("reason", Json::string(error)),
    ]);
    let session_id = params.get("sessionId").and_then(Json::as_str);
    let recorded = match run_for(shared, session_id) {
        Ok(run_id) => {
            shared
                .store
                .append_unmapped(&run_id, "hutch:policy", "permission request refused", raw)
        }
        Err(_) => shared.store.append_session_unmapped(
            "policy:permission",
            "hutch:policy",
            "permission request refused",
            raw,
        ),
    };
    if let Err(error) = recorded {
        shared.log.line(
            "supervisor",
            &format!("cannot record a permission refusal: {error}"),
        );
    }
}

fn respond(shared: &Arc<Shared>, id: &Json, params: &Json) -> Result<(), String> {
    let permission = bridge::parse_permission(params)
        .map_err(|error| format!("cannot read the permission request: {error}"))?;
    let run_id = run_for(shared, permission.session_id.as_deref())?;
    if let Some(tool) = crate::agent_bridge::permission_tool(&permission.tool) {
        return respond_bridge(shared, id, &permission, &run_id, tool);
    }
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
    let decision = bind_delegates(shared, &permission, &run_id, decision);
    let response =
        bridge::acp_response(decision, &permission.option_ids, &permission.option_kinds)?;
    send_line(shared, acp::response(id, response));
    Ok(())
}

/// An allowed `delegate` call: each delegate's model calls bill this run and
/// stop with it. A delegate that became busy meanwhile turns the allow into a
/// deny, so its calls never land in two runs.
fn bind_delegates(
    shared: &Arc<Shared>,
    permission: &bridge::AcpPermission,
    run_id: &str,
    decision: Decision,
) -> Decision {
    if decision != Decision::Allow || permission.tool != "delegate" {
        return decision;
    }
    let parent = shared
        .attribution
        .active(run_id)
        .map(|active| active.bot_id);
    let (Some(parent), Some(targets)) =
        (parent, crate::policy::delegate_targets(&permission.summary))
    else {
        return Decision::Deny;
    };
    for target in targets {
        if let Err(error) = shared.attribution.bind_delegate(run_id, &parent, &target) {
            shared
                .log
                .line("supervisor", &format!("delegate refused: {error}"));
            return Decision::Deny;
        }
    }
    decision
}

/// A bridge tool is gated by the daemon when the call arrives, with the full
/// arguments; this permission step only checks that the run was offered the
/// tool at all, so the person is asked once, not twice.
fn respond_bridge(
    shared: &Arc<Shared>,
    id: &Json,
    permission: &bridge::AcpPermission,
    run_id: &str,
    tool: &str,
) -> Result<(), String> {
    let allowed =
        shared.bridge.run_offers(run_id, tool) && !crate::agent_bridge::is_person_only(tool);
    if !allowed {
        let reason = format!("tool {tool} is not offered to this run; it was not run");
        let raw = Json::object(vec![
            ("event", Json::string("tool_refused")),
            ("tool", Json::string(tool)),
            ("reason", Json::string(&reason)),
        ]);
        if let Err(error) = shared
            .store
            .append_unmapped(run_id, "hutch:agent-bridge", &reason, raw)
        {
            shared.log.line(
                "supervisor",
                &format!("agent bridge: cannot record a refusal: {error}"),
            );
        }
    }
    let decision = if allowed {
        Decision::Allow
    } else {
        Decision::Deny
    };
    let response =
        bridge::acp_response(decision, &permission.option_ids, &permission.option_kinds)?;
    send_line(shared, acp::response(id, response));
    Ok(())
}

fn run_for(shared: &Arc<Shared>, session_id: Option<&str>) -> Result<String, String> {
    let state = lock(&shared.inner);
    if let Some(session) = session_id {
        return state
            .live_runs()
            .filter(|run| run.session_id.as_deref() == Some(session))
            .last()
            .map(|run| run.run_id.clone())
            .ok_or_else(|| format!("no live run owns session {session}"));
    }
    let mut live = state.live_runs();
    match (live.next(), live.next()) {
        (Some(run), None) => Ok(run.run_id.clone()),
        (None, _) => Err("no active run matches the permission request".to_string()),
        (Some(_), Some(_)) => Err(
            "a permission request without a session cannot name one of several runs".to_string(),
        ),
    }
}
