use std::net::TcpStream;
use std::sync::Arc;

use crate::channel::ChannelState;
use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::json::Json;
use crate::policy::{RulePatch, RuleView};
use crate::time::now_rfc3339;

use super::approvals_request::{parse_rule, reject_unknown};
use super::{respond, respond_problem, supervisor};

pub(super) fn collection(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    match request.method.as_str() {
        "GET" => list(state, stream),
        "POST" => create(state, request, stream),
        _ => not_allowed(stream),
    }
}

pub(super) fn rule(
    state: &Arc<ChannelState>,
    rule_id: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method.as_str() != "PATCH" {
        return not_allowed(stream);
    }
    let Some(key) = idempotency_key(request) else {
        return key_required(stream);
    };
    if replay(state, &key, stream)? {
        return Ok(());
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => {
            respond_problem(stream, 400, Problem::new("invalid_json", error.to_string()));
            return Ok(());
        }
    };
    let patch = match parse_patch(&body) {
        Ok(patch) => patch,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    match supervisor(state)?.edit_rule(rule_id, &patch, "client") {
        Ok(view) => {
            remember(state, key, &view);
            respond(stream, 200, &view.to_json(&now_rfc3339()));
            Ok(())
        }
        Err(error) => {
            respond_problem(
                stream,
                rule_status(error.code),
                Problem::new(error.code, error.message),
            );
            Ok(())
        }
    }
}

pub(super) fn revoke(
    state: &Arc<ChannelState>,
    rule_id: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method.as_str() != "POST" {
        return not_allowed(stream);
    }
    let Some(key) = idempotency_key(request) else {
        return key_required(stream);
    };
    if replay(state, &key, stream)? {
        return Ok(());
    }
    match supervisor(state)?.revoke_rule(rule_id, "client") {
        Ok(view) => {
            remember(state, key, &view);
            respond(stream, 200, &view.to_json(&now_rfc3339()));
            Ok(())
        }
        Err(error) => {
            respond_problem(
                stream,
                rule_status(error.code),
                Problem::new(error.code, error.message),
            );
            Ok(())
        }
    }
}

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let now = now_rfc3339();
    let values = supervisor(state)?
        .rules()
        .iter()
        .map(|view| view.to_json(&now))
        .collect();
    respond(stream, 200, &Json::Array(values));
    Ok(())
}

fn create(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let Some(key) = idempotency_key(request) else {
        return key_required(stream);
    };
    if replay(state, &key, stream)? {
        return Ok(());
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => {
            respond_problem(stream, 400, Problem::new("invalid_json", error.to_string()));
            return Ok(());
        }
    };
    let spec = match parse_rule(&body, true) {
        Ok(spec) => spec,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    match supervisor(state)?.create_rule(&spec, "client") {
        Ok(view) => {
            remember(state, key, &view);
            respond(stream, 201, &view.to_json(&now_rfc3339()));
            Ok(())
        }
        Err(error) => {
            respond_problem(
                stream,
                rule_status(error.code),
                Problem::new(error.code, error.message),
            );
            Ok(())
        }
    }
}

fn parse_patch(body: &Json) -> Result<RulePatch, Problem> {
    let object = body
        .as_object()
        .ok_or_else(|| Problem::new("invalid_body", "the body must be an object"))?;
    reject_unknown(
        object,
        &["scope_kind", "scope_value", "expires_at", "max_uses"],
    )?;
    if object.is_empty() {
        return Err(Problem::new("empty_patch", "nothing to edit"));
    }
    Ok(RulePatch {
        scope_kind: body
            .get("scope_kind")
            .and_then(Json::as_str)
            .map(str::to_string),
        scope_value: body
            .get("scope_value")
            .and_then(Json::as_str)
            .map(str::to_string),
        expires_at: body
            .get("expires_at")
            .and_then(Json::as_str)
            .map(str::to_string),
        max_uses: body.get("max_uses").and_then(Json::as_u32),
    })
}

fn replay(state: &Arc<ChannelState>, key: &str, stream: &mut TcpStream) -> Result<bool, String> {
    let existing = state
        .rule_keys
        .lock()
        .map_err(|error| error.to_string())?
        .get(key)
        .cloned();
    let Some(rule_id) = existing else {
        return Ok(false);
    };
    let now = now_rfc3339();
    let view = supervisor(state)?
        .rules()
        .into_iter()
        .find(|view| view.id == rule_id);
    match view {
        Some(view) => {
            respond(stream, 200, &view.to_json(&now));
            Ok(true)
        }
        None => {
            respond_problem(
                stream,
                404,
                Problem::new("unknown_standing_rule", "standing rule not found"),
            );
            Ok(true)
        }
    }
}

fn remember(state: &Arc<ChannelState>, key: String, view: &RuleView) {
    if let Ok(mut keys) = state.rule_keys.lock() {
        keys.insert(key, view.id.clone());
    }
}

fn idempotency_key(request: &Request) -> Option<String> {
    let key = request.header("idempotency-key")?;
    (key.len() >= 8).then(|| key.to_string())
}

fn key_required(stream: &mut TcpStream) -> Result<(), String> {
    respond_problem(
        stream,
        400,
        Problem::new("idempotency_key_required", "Idempotency-Key is required"),
    );
    Ok(())
}

fn not_allowed(stream: &mut TcpStream) -> Result<(), String> {
    respond_problem(
        stream,
        405,
        Problem::new("method_not_allowed", "method not allowed"),
    );
    Ok(())
}

fn rule_status(code: &str) -> u16 {
    match code {
        "unknown_standing_rule" => 404,
        _ => 409,
    }
}
