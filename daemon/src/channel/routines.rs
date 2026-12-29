//! C1 routine routes: `/v1/routines`.
//!
//! Routines are the person's to create, change, enable and run. These
//! routes sit behind the daemon's bearer token like every other C1 route;
//! no agent-bridge tool reaches them. Every mutating route takes an
//! `Idempotency-Key`, and every change leaves a scheduler record.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::routines::model::{self, FieldError, Routine};
use crate::routines::store;

use super::ChannelState;
use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};
use super::routines_view::{self as view, ASSISTANT_PREFIX};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "routines" {
        return None;
    }
    let method = request.method.as_str();
    Some(match (method, &parts[2..]) {
        ("GET", []) => list(state, stream),
        ("POST", []) => keyed(state, request, stream, create),
        ("POST", ["preview"]) => preview(state, request, stream),
        ("GET", ["deliveries"]) => super::routines_deliveries::deliveries(state, request, stream),
        ("GET", [id]) => get(state, id, stream),
        ("PUT", [id]) => keyed(state, request, stream, |state, body| {
            replace(state, id, body)
        }),
        ("PATCH", [id]) => keyed(state, request, stream, |state, body| {
            enable(state, id, body)
        }),
        ("DELETE", [id]) => remove(state, request, stream, id),
        ("POST", [id, "run"]) => run(state, request, stream, id),
        ("GET", [id, "runs"]) => runs(state, request, stream, id),
        (_, [] | ["preview"] | ["deliveries"] | [_] | [_, "run"] | [_, "runs"]) => fail(
            stream,
            405,
            Problem::new("method_not_allowed", "method not allowed"),
        ),
        _ => fail(
            stream,
            404,
            Problem::new("not_found", "no such routine route"),
        ),
    })
}

type Outcome = Result<(u16, Json), (u16, Problem)>;

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let routines = match store::list(&state.app_data) {
        Ok(routines) => routines,
        Err(error) => return fail(stream, 502, Problem::new("routines_unavailable", error)),
    };
    let bots = match crate::bots::config::list(&state.app_data) {
        Ok(bots) => bots,
        Err(error) => return fail(stream, 502, Problem::new("bot_config_unavailable", error)),
    };
    let mut items: Vec<Json> = routines
        .iter()
        .map(|routine| view::routine_view(state, routine))
        .collect();
    items.extend(
        bots.iter()
            .filter_map(|bot| view::assistant_view(state, bot)),
    );
    send(stream, 200, &Json::Array(items))
}

fn get(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    if let Some(bot_id) = id.strip_prefix(ASSISTANT_PREFIX) {
        let found = crate::bots::config::load_optional(&state.app_data, bot_id)
            .ok()
            .flatten()
            .and_then(|bot| view::assistant_view(state, &bot));
        return match found {
            Some(item) => send(stream, 200, &item),
            None => fail(stream, 404, unknown(id)),
        };
    }
    match store::load(&state.app_data, id) {
        Ok(Some(routine)) => send(stream, 200, &view::routine_view(state, &routine)),
        Ok(None) => fail(stream, 404, unknown(id)),
        Err(error) => fail(stream, 502, Problem::new("routines_unavailable", error)),
    }
}

fn unknown(id: &str) -> Problem {
    Problem::new("unknown_routine", format!("no routine {id}"))
}

/// Runs a mutation once per `Idempotency-Key`: a replay answers with the
/// routine as it is now instead of changing it again.
fn keyed(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    action: impl FnOnce(&Arc<ChannelState>, &Json) -> Outcome,
) -> Result<(), String> {
    let key = match idempotency(request) {
        Ok(key) => key,
        Err(problem) => return fail(stream, 400, problem),
    };
    let _guard = state.scheduler_guard();
    if let Some(id) = replayed(state, &key) {
        return get(state, &id, stream);
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error.to_string())),
    };
    match action(state, &body) {
        Ok((status, item)) => {
            if let Some(id) = item.get("id").and_then(Json::as_str) {
                remember(state, key, id);
            }
            send(stream, status, &item)
        }
        Err((status, problem)) => fail(stream, status, problem),
    }
}

fn idempotency(request: &Request) -> Result<String, Problem> {
    request
        .header("idempotency-key")
        .filter(|key| key.len() >= 8)
        .map(|key| format!("routines:{key}"))
        .ok_or_else(|| Problem::new("idempotency_key_required", "Idempotency-Key is required"))
}

fn replayed(state: &Arc<ChannelState>, key: &str) -> Option<String> {
    state.bot_keys.lock().ok()?.get(key).cloned()
}

fn remember(state: &Arc<ChannelState>, key: String, value: &str) {
    if let Ok(mut keys) = state.bot_keys.lock() {
        keys.insert(key, value.to_string());
    }
}

fn invalid(error: FieldError) -> (u16, Problem) {
    (422, view::field_problem(&error))
}

/// Parses and checks a body against the data folder: the agent must exist
/// and not be archived.
fn checked(state: &Arc<ChannelState>, body: &Json, now: &str) -> Result<Routine, (u16, Problem)> {
    let routine = model::parse(body, now).map_err(invalid)?;
    match crate::bots::config::load_optional(&state.app_data, &routine.agent) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return Err(invalid(FieldError::new(
                "unknown_agent",
                "agent",
                format!("no agent {}", routine.agent),
            )));
        }
        Err(error) => return Err((502, Problem::new("bot_config_unavailable", error))),
    }
    match crate::bots::lifecycle::is_archived(&state.app_data, &routine.agent) {
        Ok(false) => {
            view::check_watcher_sources(state, &routine)?;
            Ok(routine)
        }
        Ok(true) => Err(invalid(FieldError::new(
            "agent_archived",
            "agent",
            format!("agent {} is archived", routine.agent),
        ))),
        Err(error) => Err((502, Problem::new("bot_config_unavailable", error))),
    }
}

fn save(state: &Arc<ChannelState>, routine: &Routine, change: &str) -> Result<(), (u16, Problem)> {
    store::save(&state.app_data, routine)
        .map_err(|error| (500, Problem::new("routine_write_failed", error)))?;
    crate::scheduler::record_routine_change(state, &routine.id, change, &store::to_json(routine))
        .map_err(|error| (500, Problem::new("transcript_unavailable", error)))
}

fn create(state: &Arc<ChannelState>, body: &Json) -> Outcome {
    let now = crate::time::now_rfc3339();
    let mut routine = checked(state, body, &now)?;
    routine.created_at = now.clone();
    routine.updated_at = now;
    match store::load(&state.app_data, &routine.id) {
        Ok(None) => {}
        Ok(Some(_)) => {
            return Err((
                409,
                Problem::new("routine_exists", format!("routine {} exists", routine.id)),
            ));
        }
        Err(error) => return Err((502, Problem::new("routines_unavailable", error))),
    }
    save(state, &routine, "created")?;
    Ok((201, view::routine_view(state, &routine)))
}

fn existing(state: &Arc<ChannelState>, id: &str) -> Result<Routine, (u16, Problem)> {
    if id.starts_with(ASSISTANT_PREFIX) {
        return Err((
            409,
            Problem::new(
                "not_editable",
                "an assistant's own schedule is changed on the assistant",
            ),
        ));
    }
    match store::load(&state.app_data, id) {
        Ok(Some(routine)) => Ok(routine),
        Ok(None) => Err((404, unknown(id))),
        Err(error) => Err((502, Problem::new("routines_unavailable", error))),
    }
}

fn replace(state: &Arc<ChannelState>, id: &str, body: &Json) -> Outcome {
    let current = existing(state, id)?;
    let now = crate::time::now_rfc3339();
    let mut routine = checked(state, body, &now)?;
    if routine.id != id {
        return Err(invalid(FieldError::new(
            "invalid_field",
            "id",
            "id cannot change",
        )));
    }
    routine.created_at = current.created_at;
    routine.updated_at = now;
    save(state, &routine, "updated")?;
    Ok((200, view::routine_view(state, &routine)))
}

fn enable(state: &Arc<ChannelState>, id: &str, body: &Json) -> Outcome {
    let mut routine = existing(state, id)?;
    let wanted = match (body.as_object().map(<[_]>::len), body.get("enabled")) {
        (Some(1), Some(Json::Bool(wanted))) => *wanted,
        _ => {
            return Err(invalid(FieldError::new(
                "invalid_field",
                "enabled",
                "PATCH takes only {\"enabled\": true or false}",
            )));
        }
    };
    if wanted {
        checked(state, &store::to_json(&routine), &routine.updated_at)?;
    }
    routine.enabled = wanted;
    routine.updated_at = crate::time::now_rfc3339();
    save(state, &routine, if wanted { "enabled" } else { "disabled" })?;
    Ok((200, view::routine_view(state, &routine)))
}

fn remove(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    if let Err(problem) = idempotency(request) {
        return fail(stream, 400, problem);
    }
    let _guard = state.scheduler_guard();
    let routine = match existing(state, id) {
        Ok(routine) => routine,
        Err((404, _)) if replayed(state, &format!("routines:delete:{id}")).is_some() => {
            return send(
                stream,
                200,
                &Json::object(vec![("deleted", Json::from(true))]),
            );
        }
        Err((status, problem)) => return fail(stream, status, problem),
    };
    if let Err(error) = store::delete(&state.app_data, &routine.id) {
        return fail(stream, 500, Problem::new("routine_write_failed", error));
    }
    remember(state, format!("routines:delete:{id}"), id);
    if let Err(error) =
        crate::scheduler::record_routine_change(state, id, "deleted", &store::to_json(&routine))
    {
        return fail(stream, 500, Problem::new("transcript_unavailable", error));
    }
    send(
        stream,
        200,
        &Json::object(vec![
            ("id", Json::string(id)),
            ("deleted", Json::from(true)),
        ]),
    )
}

fn preview(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error.to_string())),
    };
    match checked(state, &body, &crate::time::now_rfc3339()) {
        Ok(routine) => send(stream, 200, &view::preview(&routine)),
        Err((status, problem)) => fail(stream, status, problem),
    }
}

fn run(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    let key = match idempotency(request) {
        Ok(key) => key,
        Err(problem) => return fail(stream, 400, problem),
    };
    let _guard = state.scheduler_guard();
    if replayed(state, &key).is_some() {
        return send(
            stream,
            200,
            &Json::object(vec![("replayed", Json::from(true))]),
        );
    }
    let routine = match existing(state, id) {
        Ok(routine) => routine,
        Err((status, problem)) => return fail(stream, status, problem),
    };
    match crate::scheduler::run_routine_now(state, &routine) {
        Ok(event) => {
            remember(state, key, id);
            send(stream, 202, &event)
        }
        Err(error) => fail(stream, 502, Problem::new("routine_run_failed", error)),
    }
}

fn runs(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    let limit = request.query_u32("limit", 50).unwrap_or(50).clamp(1, 500) as usize;
    let records = state.store.scheduler_records();
    let items = if let Some(bot_id) = id.strip_prefix(ASSISTANT_PREFIX) {
        crate::scheduler::assistant_firings(&records, bot_id, limit)
    } else {
        match store::load(&state.app_data, id) {
            Ok(Some(routine)) => crate::scheduler::routine_firings(&records, &routine, limit),
            Ok(None) => return fail(stream, 404, unknown(id)),
            Err(error) => return fail(stream, 502, Problem::new("routines_unavailable", error)),
        }
    };
    send(stream, 200, &Json::Array(items))
}

fn send(stream: &mut TcpStream, status: u16, value: &Json) -> Result<(), String> {
    respond(stream, status, value);
    Ok(())
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    respond_problem(stream, status, problem);
    Ok(())
}
