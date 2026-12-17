use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::policy::{ApprovalState, RuleSpec, SendExceptionSpec};

use super::super::problem::Problem;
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
    loop {
        let approval = supervisor(state)?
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
            Some(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

pub(super) fn decide(
    state: &std::sync::Arc<crate::channel::ChannelState>,
    approval_id: &str,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let decided_by = match client_origin(request) {
        Ok(origin) => origin,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    let Some(key) = idempotency_key(request) else {
        respond_problem(
            stream,
            400,
            Problem::new("idempotency_key_required", "Idempotency-Key is required"),
        );
        return Ok(());
    };
    if replay_decision(state, approval_id, &key, stream)? {
        return Ok(());
    }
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
    apply_decision(state, approval_id, key, decision, rule, decided_by, stream)
}

/// Map the optional `X-Hutch-Client` header to the C3 `decided_by` string.
/// Absent means the existing generic client; `android` records a
/// phone-originated decision; anything else is refused rather than echoed.
fn client_origin(request: &crate::channel::http::Request) -> Result<&'static str, Problem> {
    match request.header("x-hutch-client") {
        None => Ok("client"),
        Some(value) if value.eq_ignore_ascii_case("android") => Ok("phone"),
        Some(_) => Err(Problem::new(
            "invalid_client",
            "X-Hutch-Client must be android when present",
        )),
    }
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
    decided_by: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let outcome =
        supervisor(state)?.decide_approval_with_rule(approval_id, decision, decided_by, rule);
    match outcome {
        Ok(approval) => {
            state
                .approval_keys
                .lock()
                .map_err(|error| error.to_string())?
                .insert(key, approval_id.to_string());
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

fn parse_decision(body: &Json) -> Result<(&str, Option<RuleSpec>), Problem> {
    let object = body
        .as_object()
        .ok_or_else(|| Problem::new("invalid_body", "the body must be an object"))?;
    reject_unknown(object, &["decision", "note", "standing_rule"])?;
    let decision = body
        .get("decision")
        .and_then(Json::as_str)
        .ok_or_else(|| Problem::new("decision_required", "decision is required"))?;
    if !matches!(decision, "approve_once" | "approve_class" | "deny") {
        return Err(Problem::new(
            "invalid_decision",
            format!("unknown approval decision {decision}"),
        ));
    }
    let rule = match body.get("standing_rule") {
        None | Some(Json::Null) => None,
        Some(rule) => Some(parse_rule(rule, false)?),
    };
    Ok((decision, rule))
}

pub(super) fn parse_rule(rule: &Json, require_class: bool) -> Result<RuleSpec, Problem> {
    let object = rule
        .as_object()
        .ok_or_else(|| Problem::new("invalid_standing_rule", "standing_rule must be an object"))?;
    reject_unknown(
        object,
        &[
            "action_class",
            "scope_kind",
            "scope_value",
            "expires_at",
            "max_uses",
            "send_exception",
        ],
    )?;
    let action_class = text(rule, "action_class").unwrap_or_default();
    if require_class && action_class.is_empty() {
        return Err(Problem::new(
            "invalid_standing_rule",
            "action_class is required",
        ));
    }
    let scope_kind = text(rule, "scope_kind")
        .ok_or_else(|| Problem::new("invalid_standing_rule", "scope_kind is required"))?;
    let scope_value = text(rule, "scope_value")
        .ok_or_else(|| Problem::new("invalid_standing_rule", "scope_value is required"))?;
    let expires_at = text(rule, "expires_at")
        .ok_or_else(|| Problem::new("invalid_standing_rule", "expires_at is required"))?;
    let max_uses = rule
        .get("max_uses")
        .and_then(Json::as_u32)
        .ok_or_else(|| Problem::new("invalid_standing_rule", "max_uses is required"))?;
    let send_exception = match rule.get("send_exception") {
        None | Some(Json::Null) => None,
        Some(value) => Some(parse_send_exception(value)?),
    };
    Ok(RuleSpec {
        action_class,
        scope_kind,
        scope_value,
        expires_at,
        max_uses,
        send_exception,
    })
}

fn parse_send_exception(value: &Json) -> Result<SendExceptionSpec, Problem> {
    let object = value
        .as_object()
        .ok_or_else(|| Problem::new("invalid_standing_rule", "send_exception must be an object"))?;
    reject_unknown(
        object,
        &[
            "thread_id",
            "user_participated",
            "same_recipients",
            "attachment_count",
            "recipients",
        ],
    )?;
    let recipients = value
        .get("recipients")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(SendExceptionSpec {
        thread_id: text(value, "thread_id")
            .ok_or_else(|| Problem::new("invalid_standing_rule", "thread_id is required"))?,
        user_participated: value
            .get("user_participated")
            .and_then(Json::as_bool)
            .ok_or_else(|| {
                Problem::new("invalid_standing_rule", "user_participated is required")
            })?,
        same_recipients: value
            .get("same_recipients")
            .and_then(Json::as_bool)
            .ok_or_else(|| Problem::new("invalid_standing_rule", "same_recipients is required"))?,
        attachment_count: value
            .get("attachment_count")
            .and_then(Json::as_u32)
            .ok_or_else(|| Problem::new("invalid_standing_rule", "attachment_count is required"))?,
        recipients,
    })
}

pub(super) fn text(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

pub(super) fn reject_unknown(object: &[(String, Json)], allowed: &[&str]) -> Result<(), Problem> {
    for (key, _) in object {
        if !allowed.contains(&key.as_str()) {
            return Err(Problem::new(
                "unknown_field",
                format!("unknown field {key}"),
            ));
        }
    }
    Ok(())
}
