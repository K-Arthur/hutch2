//! C1 hook routes, behind the daemon's bearer token: list webhook triggers
//! and their deliveries, and issue or revoke a trigger's own hook token.
//! A token is returned once, when it is issued, and never again.

use std::net::TcpStream;
use std::sync::Arc;

use crate::bots::triggers::EventTrigger;
use crate::hooks::tokens;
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

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let bots = match crate::bots::config::list(&state.app_data) {
        Ok(bots) => bots,
        Err(error) => return fail(stream, 502, Problem::new("bot_config_unavailable", error)),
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
            let path = tokens::normalize(path);
            let token = issued
                .iter()
                .find(|entry| entry.bot_id == bot.id && entry.path == path);
            let last = crate::scheduler::hook_deliveries::list(&records, Some(&path), 1);
            items.push(Json::object(vec![
                ("bot_id", Json::string(&bot.id)),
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
            ]));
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

fn target(state: &Arc<ChannelState>, bot_id: &str, path: &str) -> Result<String, (u16, Problem)> {
    match tokens::trigger_exists(&state.app_data, bot_id, path) {
        Ok(true) => Ok(tokens::normalize(path)),
        Ok(false) => Err((
            422,
            Problem::new(
                "unknown_trigger",
                format!("assistant {bot_id} has no webhook trigger on {path}"),
            ),
        )),
        Err(error) => Err((502, Problem::new("bot_config_unavailable", error))),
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
    let (Some(bot_id), Some(path)) = (
        body.get("bot_id").and_then(Json::as_str),
        body.get("path").and_then(Json::as_str),
    ) else {
        let problem = Problem::new("invalid_body", "send bot_id and path");
        return fail(stream, 400, problem);
    };
    let issued = issue_for(state, bot_id, path);
    match issued {
        Ok(answer) => {
            if let Ok(mut keys) = state.bot_keys.lock() {
                keys.insert(key, bot_id.to_string());
            }
            send(stream, 201, &answer)
        }
        Err((status, problem)) => fail(stream, status, problem),
    }
}

fn issue_for(state: &Arc<ChannelState>, bot_id: &str, path: &str) -> Result<Json, (u16, Problem)> {
    let path = target(state, bot_id, path)?;
    let now = crate::time::now_rfc3339();
    let token = tokens::issue(&state.app_data, bot_id, &path, &now)
        .map_err(|error| (500, Problem::new("hook_token_write_failed", error)))?;
    audit(state, bot_id, &path, "issued", &now);
    Ok(Json::object(vec![
        ("bot_id", Json::string(bot_id)),
        ("path", Json::string(&path)),
        ("inbound_path", Json::string(format!("/hooks{path}"))),
        ("header", Json::string("X-Hutch-Hook-Token")),
        ("token", Json::string(token)),
        ("created_at", Json::string(&now)),
        (
            "note",
            Json::string("Hutch keeps only a digest of this token; it is not shown again."),
        ),
    ]))
}

fn revoke(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let (Some(bot_id), Some(path)) = (request.query_value("bot_id"), request.query_value("path"))
    else {
        let problem = Problem::new("invalid_query", "send bot_id and path");
        return fail(stream, 400, problem);
    };
    let _guard = state.scheduler_guard();
    let path = tokens::normalize(path);
    match tokens::revoke(&state.app_data, bot_id, &path) {
        Ok(revoked) => {
            if revoked {
                audit(state, bot_id, &path, "revoked", &crate::time::now_rfc3339());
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
fn audit(state: &Arc<ChannelState>, bot_id: &str, path: &str, change: &str, now: &str) {
    let entry = Json::object(vec![
        ("path", Json::string(path)),
        ("route", Json::string("token")),
        ("bot_id", Json::string(bot_id)),
        ("status", Json::string(format!("token_{change}"))),
        ("received_at", Json::string(now)),
    ]);
    if let Err(error) = crate::scheduler::hook_deliveries::record(state, entry) {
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
