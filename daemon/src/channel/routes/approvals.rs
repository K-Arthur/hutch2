use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::policy::{ApprovalState, RuleSpec};

use super::super::problem::Problem;
use super::approvals_request::parse_decision;
use super::{respond, respond_problem, supervisor};

pub(super) fn list(
    state: &std::sync::Arc<crate::channel::ChannelState>,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let filter = match request.query_value("state") {
        Some(value) => match ApprovalState::parse(value) {
            Some(state) => Some(state),
            None => {
                respond_problem(
                    stream,
                    400,
                    Problem::new("bad_query", format!("unknown approval state {value}")),
                );
                return Ok(());
            }
        },
        None => None,
    };
    let run_id = request.query_value("run_id");
    let approvals = supervisor(state)?
        .approvals(filter)
        .map_err(|error| error.to_string())?;
    let values = approvals
        .into_iter()
        .filter(|approval| run_id.is_none_or(|id| approval.run_id == id))
        .map(|approval| approval.to_json())
        .collect();
    respond(stream, 200, &Json::Array(values));
    Ok(())
}

pub(super) fn get(
    state: &std::sync::Arc<crate::channel::ChannelState>,
    approval_id: &str,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let wait = request.query_u32("wait_seconds", 0).unwrap_or(0).min(60);
    let deadline = Instant::now() + Duration::from_secs(u64::from(wait));
    let policy = { supervisor(state)?.policy() };
    loop {
        let seen = policy.approval_generation();
        let approval = policy
            .approval(approval_id)
            .map_err(|error| error.to_string())?;
        match approval {
            None => {
                respond_problem(
                    stream,
                    404,
                    Problem::new("approval_not_found", "approval not found"),
                );
                return Ok(());
            }
            Some(approval) if !approval.is_pending() || wait == 0 || Instant::now() >= deadline => {
                respond(stream, 200, &approval.to_json());
                return Ok(());
            }
            Some(approval) => {
                let pause = wait_pause(deadline, &approval.expires_at);
                policy.wait_for_approval_change(approval_id, seen, pause);
            }
        }
    }
}

/// `GET /v1/approvals/{id}/screenshot`: the redacted PNG of a computer
/// approval, read from the local store; private runs have none.
pub(super) fn screenshot(
    state: &std::sync::Arc<crate::channel::ChannelState>,
    approval_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let approval = supervisor(state)?
        .approval(approval_id)
        .map_err(|error| error.to_string())?;
    let Some(approval) = approval else {
        respond_problem(
            stream,
            404,
            Problem::new("approval_not_found", "approval not found"),
        );
        return Ok(());
    };
    let Some(shot) = approval
        .computer
        .as_ref()
        .and_then(|computer| computer.get("screenshot"))
        .filter(|shot| !matches!(shot, Json::Null))
    else {
        respond_problem(
            stream,
            404,
            Problem::new("screenshot_not_found", "this approval has no picture"),
        );
        return Ok(());
    };
    let artifact_id = shot.get("artifact_id").and_then(Json::as_str).unwrap_or("");
    let expires_at = shot.get("expires_at").and_then(Json::as_str).unwrap_or("");
    let sha256 = shot.get("sha256").and_then(Json::as_str).unwrap_or("");
    let now = crate::time::now_rfc3339();
    let bytes = if approval.is_computer() {
        state
            .computer
            .read_screenshot(artifact_id, expires_at, sha256, &now)
    } else {
        None
    };
    match bytes {
        Some(bytes) => crate::channel::http::respond(stream, 200, "image/png", &bytes)
            .map_err(|error| error.to_string()),
        None => {
            respond_problem(
                stream,
                404,
                Problem::new(
                    "screenshot_not_found",
                    "the picture is gone, expired or was never kept",
                ),
            );
            Ok(())
        }
    }
}

fn wait_pause(deadline: Instant, expires_at: &str) -> Duration {
    let remaining = deadline.saturating_duration_since(Instant::now());
    let expiry = crate::time::duration_until(expires_at).unwrap_or(remaining);
    let pause = remaining.min(expiry);
    if pause.is_zero() {
        Duration::from_millis(1)
    } else {
        pause
    }
}

pub(super) fn decide(
    state: &std::sync::Arc<crate::channel::ChannelState>,
    approval_id: &str,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if let Err(problem) = super::approvals_origin::check_client_header(request) {
        respond_problem(stream, 400, problem);
        return Ok(());
    }
    let Some(key) = idempotency_key(request) else {
        respond_problem(
            stream,
            400,
            Problem::new("idempotency_key_required", "Idempotency-Key is required"),
        );
        return Ok(());
    };
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => {
            respond_problem(stream, 400, Problem::new("invalid_json", error.to_string()));
            return Ok(());
        }
    };
    let (decision, rule) = match parse_decision(&body) {
        Ok(parsed) => parsed,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    let origin = match super::approvals_origin::resolve(state, request, approval_id, decision) {
        Ok(origin) => origin,
        Err(problem) => {
            let status = origin_status_for(&problem.code);
            respond_problem(stream, status, problem);
            return Ok(());
        }
    };
    if replay_decision(state, approval_id, &key, stream)? {
        return Ok(());
    }
    apply_decision(state, approval_id, key, decision, rule, &origin, stream)
}

fn replay_decision(
    state: &std::sync::Arc<crate::channel::ChannelState>,
    approval_id: &str,
    key: &str,
    stream: &mut TcpStream,
) -> Result<bool, String> {
    let existing = state
        .approval_keys
        .lock()
        .map_err(|error| error.to_string())?
        .get(key)
        .cloned();
    let Some(existing) = existing else {
        return Ok(false);
    };
    if existing != approval_id {
        respond_problem(
            stream,
            409,
            Problem::new(
                "idempotency_key_reused",
                "this Idempotency-Key already decided another approval",
            ),
        );
        return Ok(true);
    }
    respond_current(state, approval_id, stream)?;
    Ok(true)
}

fn apply_decision(
    state: &std::sync::Arc<crate::channel::ChannelState>,
    approval_id: &str,
    key: String,
    decision: &str,
    rule: Option<RuleSpec>,
    origin: &super::approvals_origin::DecisionOrigin,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let outcome = supervisor(state)?.decide_approval_with_rule(
        approval_id,
        decision,
        origin.decided_by,
        rule,
    );
    match outcome {
        Ok(approval) => {
            super::approvals_origin::record_nonce(state, origin)?;
            state
                .approval_keys
                .lock()
                .map_err(|error| error.to_string())?
                .insert(key, approval_id.to_string());
            crate::mail::send::on_approval_decided(std::sync::Arc::clone(&state.mail), &approval);
            respond(stream, 200, &approval.to_json());
            Ok(())
        }
        Err(error) => {
            respond_problem(
                stream,
                status_for(error.code),
                Problem::new(error.code, error.message),
            );
            Ok(())
        }
    }
}

fn respond_current(
    state: &std::sync::Arc<crate::channel::ChannelState>,
    approval_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    match supervisor(state)?
        .approval(approval_id)
        .map_err(|error| error.to_string())?
    {
        Some(approval) => {
            respond(stream, 200, &approval.to_json());
            Ok(())
        }
        None => {
            respond_problem(
                stream,
                404,
                Problem::new("approval_not_found", "approval not found"),
            );
            Ok(())
        }
    }
}

fn idempotency_key(request: &crate::channel::http::Request) -> Option<String> {
    let key = request.header("idempotency-key")?;
    (key.len() >= 8).then(|| key.to_string())
}

fn status_for(code: &str) -> u16 {
    match code {
        "unknown_approval" => 404,
        _ => 409,
    }
}

fn origin_status_for(code: &str) -> u16 {
    match code {
        "phone_signature_required" | "phone_signature_invalid" | "phone_device_not_paired" => 403,
        "decision_replayed" => 409,
        "push_registry_unavailable" | "decision_replay_unavailable" => 503,
        _ => 400,
    }
}
