//! C1 agent routes: `/v1/agents` and `/v1/agent-templates`.
//!
//! Agents are the same records `/v1/bots` serves, with lifecycle state and
//! origin added. Every mutating route takes an `Idempotency-Key`; a replayed
//! key returns the agent it first produced. Archiving takes the agent out of
//! service at once through the supervisor, never only by hiding it.

use std::net::TcpStream;
use std::sync::Arc;

use crate::agents;
use crate::bots::config::BotError;
use crate::bots::lifecycle::AgentState;
use crate::channel::ChannelState;
use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::json::Json;
use crate::store::EventType;

use super::routes::{self, respond, respond_problem};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() == 2 && parts[0] == "v1" && parts[1] == "agent-templates" {
        return Some(match request.method.as_str() {
            "GET" => send(stream, 200, &agents::templates(&state.app_data)),
            _ => not_allowed(stream),
        });
    }
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "agents" {
        return None;
    }
    Some(match (request.method.as_str(), parts.len()) {
        ("GET", 2) => list(state, request, stream),
        ("POST", 2) => mutate(state, request, stream, Action::Create),
        ("GET", 3) => get(state, parts[2], stream),
        ("PATCH", 3) => mutate(state, request, stream, Action::Patch(parts[2])),
        ("POST", 4) if parts[3] == "clone" => {
            mutate(state, request, stream, Action::Clone(parts[2]))
        }
        (_, 2..=4) => not_allowed(stream),
        _ => not_found(stream),
    })
}

enum Action<'a> {
    Create,
    Patch(&'a str),
    Clone(&'a str),
}

fn router(
    state: &Arc<ChannelState>,
) -> Result<Option<Arc<crate::provider::RouterConfig>>, Problem> {
    state
        .config_cache
        .router(&state.app_data)
        .map_err(|error| Problem::new("bot_config_unavailable", error))
}

fn list(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let filter = match request
        .query_value("state")
        .map(AgentState::parse)
        .transpose()
    {
        Ok(filter) => filter,
        Err(error) => return fail(stream, 400, Problem::new("invalid_query", error)),
    };
    let router = match router(state) {
        Ok(router) => router,
        Err(problem) => return fail(stream, 502, problem),
    };
    match agents::list(&state.app_data, router.as_deref(), filter) {
        Ok(views) => send(stream, 200, &Json::Array(views)),
        Err(error) => fail_bot(stream, error),
    }
}

fn get(state: &Arc<ChannelState>, agent_id: &str, stream: &mut TcpStream) -> Result<(), String> {
    let router = match router(state) {
        Ok(router) => router,
        Err(problem) => return fail(stream, 502, problem),
    };
    match agents::view(&state.app_data, agent_id, router.as_deref()) {
        Ok(view) => send(stream, 200, &view),
        Err(error) => fail_bot(stream, error),
    }
}

fn mutate(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    action: Action<'_>,
) -> Result<(), String> {
    let Some(key) = request
        .header("idempotency-key")
        .filter(|key| key.len() >= 8)
        .map(|key| format!("agents:{key}"))
    else {
        return fail(
            stream,
            400,
            Problem::new("idempotency_key_required", "Idempotency-Key is required"),
        );
    };
    let guard = super::lock(&state.bot_mutations);
    if let Some(existing) = replayed(state, &key) {
        drop(guard);
        return get(state, &existing, stream);
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => {
            drop(guard);
            return fail(stream, 400, Problem::new("invalid_json", error.to_string()));
        }
    };
    let (status, result) = match action {
        Action::Create => (201, create(state, &body)),
        Action::Patch(id) => (200, patch(state, id, &body)),
        Action::Clone(id) => (201, agents::clone_from_json(&state.app_data, id, &body)),
    };
    let result = result.and_then(|view| record(state, &action, &body, &view).map(|()| view));
    let reply = match result {
        Ok(view) => {
            if let Some(id) = view.get("id").and_then(Json::as_str)
                && let Ok(mut keys) = state.bot_keys.lock()
            {
                keys.insert(key, id.to_string());
            }
            Ok((status, view))
        }
        Err(error) => Err(error),
    };
    drop(guard);
    match reply {
        Ok((status, view)) => send(stream, status, &view),
        Err(error) => fail_bot(stream, error),
    }
}

/// A plain create takes the bot body; `{"template_id": ...}` adds a
/// ready-made agent from the catalog instead.
fn create(state: &Arc<ChannelState>, body: &Json) -> Result<Json, BotError> {
    let Some(template) = body.get("template_id") else {
        let created = crate::bots::create_from_json(&state.app_data, body)?;
        return view_of(state, &created);
    };
    let template = template
        .as_str()
        .ok_or_else(|| BotError::invalid("template_id must be a string"))?;
    if body.as_object().is_some_and(|object| object.len() != 1) {
        return Err(BotError::invalid(
            "a template create takes only template_id",
        ));
    }
    let added = crate::ready_made::add(&state.app_data, &state.store, template)
        .map_err(|error| BotError::new(error.code, error.message))?;
    let id = added
        .get("bot_id")
        .and_then(Json::as_str)
        .unwrap_or(template);
    agents::view(&state.app_data, id, None)
}

/// `{"state": "archived" | "active"}` archives or restores and must stand
/// alone; any other body edits the agent as `/v1/bots` does.
fn patch(state: &Arc<ChannelState>, agent_id: &str, body: &Json) -> Result<Json, BotError> {
    let Some(wanted) = body.get("state") else {
        let patched = crate::bots::patch_from_json(&state.app_data, agent_id, body)?;
        return view_of(state, &patched);
    };
    if body.as_object().is_some_and(|object| object.len() != 1) {
        return Err(BotError::invalid("state must be changed on its own"));
    }
    let wanted = wanted
        .as_str()
        .ok_or_else(|| BotError::invalid("state must be a string"))
        .and_then(|value| AgentState::parse(value).map_err(BotError::invalid))?;
    agents::set_state(&state.app_data, agent_id, wanted)?;
    if wanted == AgentState::Archived {
        let supervisor =
            routes::supervisor(state).map_err(|error| BotError::new("backend_error", error))?;
        supervisor
            .retire_agent(agent_id)
            .map_err(|error| BotError::new("backend_error", error.to_string()))?;
    }
    agents::view(&state.app_data, agent_id, None)
}

/// Writes the C3 agent record for a change that has already been saved.
fn record(
    state: &Arc<ChannelState>,
    action: &Action<'_>,
    body: &Json,
    view: &Json,
) -> Result<(), BotError> {
    let id = view.get("id").and_then(Json::as_str).unwrap_or("");
    let now = crate::time::now_rfc3339();
    let (event_type, entries) = match action {
        Action::Create => (
            EventType::AgentCreated,
            vec![("origin", view.get("origin").cloned().unwrap_or(Json::Null))],
        ),
        Action::Clone(source) => (
            EventType::AgentCloned,
            vec![("source_id", Json::string(*source))],
        ),
        Action::Patch(_) => match body.get("state").and_then(Json::as_str) {
            Some(wanted) => (
                EventType::AgentArchived,
                vec![("archived", Json::from(wanted == "archived"))],
            ),
            None => {
                let changed = body
                    .as_object()
                    .map(|object| object.iter().map(|(key, _)| Json::string(key)).collect())
                    .unwrap_or_default();
                (
                    EventType::AgentUpdated,
                    vec![("changed", Json::Array(changed))],
                )
            }
        },
    };
    state
        .store
        .append_agent(event_type, id, &now, entries)
        .map(|_| ())
        .map_err(|error| {
            BotError::new(
                "transcript_unavailable",
                format!("the agent was saved but its transcript record failed: {error}"),
            )
        })
}

fn view_of(state: &Arc<ChannelState>, bot_view: &Json) -> Result<Json, BotError> {
    let id = bot_view
        .get("id")
        .and_then(Json::as_str)
        .ok_or_else(|| BotError::new("internal_error", "the saved agent has no id"))?;
    agents::view(&state.app_data, id, None)
}

fn replayed(state: &Arc<ChannelState>, key: &str) -> Option<String> {
    state.bot_keys.lock().ok()?.get(key).cloned()
}

fn status(code: &str) -> u16 {
    match code {
        "unknown_bot" | "unknown_ready_made" => 404,
        "bot_exists"
        | "ready_made_exists"
        | "memory_exists"
        | "workspace_exists"
        | "main_agent_not_archivable"
        | "router_config_unavailable"
        | "workspace_not_set"
        | "delegate_archived"
        | "delegate_wider" => 409,
        "backend_error" => 502,
        "internal_error" | "ready_made_write_failed" | "transcript_unavailable" => 500,
        _ => 400,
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

fn fail_bot(stream: &mut TcpStream, error: BotError) -> Result<(), String> {
    fail(
        stream,
        status(error.code),
        Problem::new(error.code, error.message),
    )
}

fn not_allowed(stream: &mut TcpStream) -> Result<(), String> {
    fail(
        stream,
        405,
        Problem::new("method_not_allowed", "method not allowed"),
    )
}

fn not_found(stream: &mut TcpStream) -> Result<(), String> {
    fail(
        stream,
        404,
        Problem::new("not_found", "no such agent route"),
    )
}
