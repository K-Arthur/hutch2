//! C1 hook routes, behind the daemon's bearer token: list webhook triggers
//! (assistants and routines) and their deliveries, and issue or revoke a
//! trigger's own hook token. A token is returned once, when it is issued,
//! and never again.

use std::net::TcpStream;
use std::sync::Arc;

use crate::bots::triggers::EventTrigger;
use crate::hooks::tokens::{self, TARGET_BOT, TARGET_ROUTINE};
use crate::json::Json;

use super::ChannelState;
use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "hooks" {
        return None;
    }
    Some(match (request.method.as_str(), &parts[2..]) {
        ("GET", []) => list(state, stream),
        ("GET", ["deliveries"]) => deliveries(state, request, stream),
        ("POST", ["token"]) => issue(state, request, stream),
        ("DELETE", ["token"]) => revoke(state, request, stream),
        (_, [] | ["deliveries"] | ["token"]) => fail(
            stream,
            405,
            Problem::new("method_not_allowed", "method not allowed"),
        ),
        _ => fail(stream, 404, Problem::new("not_found", "no such hook route")),
    })
}

fn trigger_entry(
    target_kind: &str,
    target_id: &str,
    path: &str,
    issued: &[tokens::HookToken],
    records: &[Json],
) -> Json {
    let path = tokens::normalize(path);
    let token = issued.iter().find(|entry| {
        entry.target_kind == target_kind && entry.target_id == target_id && entry.path == path
    });
    let last = crate::scheduler::hook_deliveries::list(records, Some(&path), 1);
    let mut entries = vec![
        ("target_kind", Json::string(target_kind)),
        ("target_id", Json::string(target_id)),
        ("path", Json::string(&path)),
        ("inbound_path", Json::string(format!("/hooks{path}"))),
        ("token_set", Json::from(token.is_some())),
        (
            "token_created_at",
            Json::from(token.map(|entry| entry.created_at.clone())),
        ),
        (
            "last_delivery",
            last.into_iter().next().unwrap_or(Json::Null),
        ),
    ];
    if target_kind == TARGET_BOT {
        entries.push(("bot_id", Json::string(target_id)));
    } else {
        entries.push(("routine_id", Json::string(target_id)));
    }
    Json::object(entries)
}

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let bots = match crate::bots::config::list(&state.app_data) {
        Ok(bots) => bots,
        Err(error) => return fail(stream, 502, Problem::new("bot_config_unavailable", error)),
    };
    let routines = match crate::routines::store::list(&state.app_data) {
        Ok(routines) => routines,
        Err(error) => return fail(stream, 502, Problem::new("routines_unavailable", error)),
    };
    let issued = match tokens::list(&state.app_data) {
        Ok(issued) => issued,
        Err(error) => return fail(stream, 502, Problem::new("hook_tokens_unavailable", error)),
    };
    let records = state.store.scheduler_records();
    let mut items = Vec::new();
    for bot in &bots {
        for trigger in &bot.triggers {
            let EventTrigger::Webhook { path } = trigger else {
                continue;
            };
            items.push(trigger_entry(TARGET_BOT, &bot.id, path, &issued, &records));
        }
    }
    for routine in &routines {
        for trigger in &routine.triggers {
            if let crate::routines::model::RoutineTrigger::Webhook { path } = trigger {
                items.push(trigger_entry(
                    TARGET_ROUTINE,
                    &routine.id,
                    path,
                    &issued,
                    &records,
                ));
            }
        }
    }
    send(stream, 200, &Json::Array(items))
}

fn deliveries(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let limit = request.query_u32("limit", 50).unwrap_or(50).clamp(1, 500) as usize;
    let path = request.query_value("path").map(tokens::normalize);
    let records = state.store.scheduler_records();
    let items = crate::scheduler::hook_deliveries::list(&records, path.as_deref(), limit);
    send(stream, 200, &Json::Array(items))
}

struct Target {
    kind: &'static str,
    id: String,
}

fn target_kind(value: Option<&str>) -> Result<&'static str, Problem> {
    match value {
        None | Some(TARGET_BOT) => Ok(TARGET_BOT),
        Some(TARGET_ROUTINE) => Ok(TARGET_ROUTINE),
        Some(other) => Err(Problem::new(
            "invalid_target_kind",
            format!("target_kind must be bot or routine, not {other}"),
        )),
    }
}

fn trigger_exists(state: &Arc<ChannelState>, target: &Target, path: &str) -> Result<bool, String> {
    match target.kind {
        TARGET_ROUTINE => {
            let wanted = tokens::normalize(path);
            Ok(crate::routines::store::load(&state.app_data, &target.id)?.is_some_and(|routine| {
                routine.triggers.iter().any(
                    |trigger| matches!(trigger, crate::routines::model::RoutineTrigger::Webhook { path } if *path == wanted),
                )
            }))
        }
        _ => tokens::trigger_exists(&state.app_data, &target.id, path),
    }
}

fn check_target(
    state: &Arc<ChannelState>,
    target: &Target,
    path: &str,
) -> Result<String, (u16, Problem)> {
    match trigger_exists(state, target, path) {
        Ok(true) => Ok(tokens::normalize(path)),
        Ok(false) => Err((
            422,
            Problem::new(
                "unknown_trigger",
                format!(
                    "{} {} has no webhook trigger on {path}",
                    target.kind, target.id
                ),
            ),
        )),
        Err(error) => {
            let code = if target.kind == TARGET_ROUTINE {
                "routines_unavailable"
            } else {
                "bot_config_unavailable"
            };
            Err((502, Problem::new(code, error)))
        }
    }
}

fn issue(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let Some(key) = request
        .header("idempotency-key")
        .filter(|key| key.len() >= 8)
        .map(|key| format!("hooks:{key}"))
    else {
        let problem = Problem::new("idempotency_key_required", "Idempotency-Key is required");
        return fail(stream, 400, problem);
    };
    let _guard = state.scheduler_guard();
    if state
        .bot_keys
        .lock()
        .is_ok_and(|keys| keys.contains_key(&key))
    {
        let replay = Json::object(vec![("replayed", Json::from(true)), ("token", Json::Null)]);
        return send(stream, 200, &replay);
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error.to_string())),
    };
    let (target, path) = match parse_issue_body(&body) {
        Ok(parsed) => parsed,
        Err(problem) => return fail(stream, 400, problem),
    };
    match issue_for(state, &target, &path) {
        Ok(answer) => {
            if let Ok(mut keys) = state.bot_keys.lock() {
                keys.insert(key, target.id.clone());
            }
            send(stream, 201, &answer)
        }
        Err((status, problem)) => fail(stream, status, problem),
    }
}

fn parse_issue_body(body: &Json) -> Result<(Target, String), Problem> {
    let kind = target_kind(body.get("target_kind").and_then(Json::as_str))?;
    let id = if kind == TARGET_ROUTINE {
        body.get("target_id")
            .or_else(|| body.get("routine_id"))
            .and_then(Json::as_str)
    } else {
        body.get("target_id")
            .or_else(|| body.get("bot_id"))
            .and_then(Json::as_str)
    };
    let path = body.get("path").and_then(Json::as_str);
    match (id, path) {
        (Some(id), Some(path)) => Ok((
            Target {
                kind,
                id: id.to_string(),
            },
            path.to_string(),
        )),
        _ => Err(Problem::new(
            "invalid_body",
            "send path and target_id (or bot_id for an assistant)",
        )),
    }
}

fn issue_for(
    state: &Arc<ChannelState>,
    target: &Target,
    path: &str,
) -> Result<Json, (u16, Problem)> {
    let path = check_target(state, target, path)?;
    let now = crate::time::now_rfc3339();
    let token = tokens::issue_target(&state.app_data, target.kind, &target.id, &path, &now)
        .map_err(|error| (500, Problem::new("hook_token_write_failed", error)))?;
    audit(state, target, &path, "issued", &now);
    let mut entries = vec![
        ("target_kind", Json::string(target.kind)),
        ("target_id", Json::string(&target.id)),
        ("path", Json::string(&path)),
        ("inbound_path", Json::string(format!("/hooks{path}"))),
        ("header", Json::string("X-Hutch-Hook-Token")),
        ("token", Json::string(token)),
        ("created_at", Json::string(&now)),
        (
            "note",
            Json::string("Hutch keeps only a digest of this token; it is not shown again."),
        ),
    ];
    if target.kind == TARGET_BOT {
        entries.push(("bot_id", Json::string(&target.id)));
    } else {
        entries.push(("routine_id", Json::string(&target.id)));
    }
    Ok(Json::object(entries))
}

fn revoke_target_from_query(request: &Request) -> Result<(Target, String), Problem> {
    let kind = target_kind(request.query_value("target_kind"))?;
    let id = if kind == TARGET_ROUTINE {
        request
            .query_value("target_id")
            .or_else(|| request.query_value("routine_id"))
    } else {
        request
            .query_value("target_id")
            .or_else(|| request.query_value("bot_id"))
    };
    let path = request.query_value("path");
    match (id, path) {
        (Some(id), Some(path)) => Ok((
            Target {
                kind,
                id: id.to_string(),
            },
            path.to_string(),
        )),
        _ => Err(Problem::new(
            "invalid_query",
            "send path and target_id (or bot_id for an assistant)",
        )),
    }
}

fn revoke(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let (target, path) = match revoke_target_from_query(request) {
        Ok(parsed) => parsed,
        Err(problem) => return fail(stream, 400, problem),
    };
    let _guard = state.scheduler_guard();
    let path = tokens::normalize(&path);
    match tokens::revoke_target(&state.app_data, target.kind, &target.id, &path) {
        Ok(revoked) => {
            if revoked {
                audit(
                    state,
                    &target,
                    &path,
                    "revoked",
                    &crate::time::now_rfc3339(),
                );
            }
            send(
                stream,
                200,
                &Json::object(vec![("revoked", Json::from(revoked))]),
            )
        }
        Err(error) => fail(stream, 500, Problem::new("hook_token_write_failed", error)),
    }
}

/// A record that a token was issued or revoked. The token itself is never
/// recorded.
fn audit(state: &Arc<ChannelState>, target: &Target, path: &str, change: &str, now: &str) {
    let mut entries = vec![
        ("path", Json::string(path)),
        ("route", Json::string("token")),
        ("target_kind", Json::string(target.kind)),
        ("target_id", Json::string(&target.id)),
        ("status", Json::string(format!("token_{change}"))),
        ("received_at", Json::string(now)),
    ];
    if target.kind == TARGET_BOT {
        entries.push(("bot_id", Json::string(&target.id)));
    }
    if let Err(error) = crate::scheduler::hook_deliveries::record(state, Json::object(entries)) {
        eprintln!("hutch hooks: cannot record a token change: {error}");
    }
}

fn send(stream: &mut TcpStream, status: u16, value: &Json) -> Result<(), String> {
    respond(stream, status, value);
    Ok(())
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    respond_problem(stream, status, problem);
    Ok(())
}
