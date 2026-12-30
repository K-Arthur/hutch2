use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::supervisor::{Supervisor, SupervisorError};

use super::problem::Problem;
use super::{ChannelState, http, status};

mod account;
mod approvals;
mod approvals_origin;
mod approvals_request;
mod pairing;
mod push;
mod push_request;
mod rules;
pub(crate) mod stream;
mod vault;
mod vault_admin;

pub(crate) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let parts: Vec<&str> = request
        .path
        .trim_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if let Some(result) = daemon_route(state, request, stream, &parts) {
        return result;
    }
    if let Some(result) = extension_route(state, request, stream, &parts) {
        return result;
    }
    if let Some(result) = super::proposals::route(state, request, stream, &parts) {
        return result;
    }
    if let Some(result) = runs_route(state, request, stream, &parts) {
        return result;
    }
    not_found(stream, &request.path)
}

fn daemon_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() != 3 || parts[0] != "v1" || parts[1] != "daemon" {
        return None;
    }
    Some(match (request.method.as_str(), parts[2]) {
        ("GET", "status") => daemon_status(state, stream),
        ("POST", "start") => daemon_start(state, stream),
        ("POST", "stop") => daemon_stop(state, stream),
        ("POST", "shutdown") => daemon_shutdown(state, stream),
        _ => not_found(stream, &request.path),
    })
}

fn extension_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    super::automation::route(state, request, stream, parts)
        .or_else(|| super::computer::route(state, request, stream, parts))
        .or_else(|| super::agents::route(state, request, stream, parts))
        .or_else(|| super::routines::route(state, request, stream, parts))
        .or_else(|| super::hooks::route(state, request, stream, parts))
        .or_else(|| super::conversations::route(state, request, stream, parts))
        .or_else(|| super::bot_packages::route(state, request, stream, parts))
        .or_else(|| super::export::route(state, request, stream, parts))
        .or_else(|| lifecycle_route(state, request, stream, parts))
        .or_else(|| account::route(state, request, stream, parts))
        .or_else(|| push::route(state, request, stream, parts))
        .or_else(|| pairing::route(state, request, stream, parts))
        .or_else(|| super::setup::route(state, request, stream, parts))
        .or_else(|| super::feed::route(state, request, stream, parts))
        .or_else(|| super::provider::extension_route(state, request, stream, parts))
        .or_else(|| super::websearch::route(state, request, stream, parts))
        .or_else(|| super::spend::route(state, request, stream, parts))
        .or_else(|| super::coding_workspace::route(state, request, stream, parts))
        .or_else(|| super::coding::route(state, request, stream, parts))
        .or_else(|| super::voice::route(state, request, stream, parts))
        .or_else(|| super::ready_made::route(state, request, stream, parts))
        .or_else(|| super::mail::route(state, request, stream, parts))
        .or_else(|| super::media::route(state, request, stream, parts))
        .or_else(|| super::studio::route(state, request, stream, parts))
        .or_else(|| vault::route(state, request, stream, parts))
}

fn runs_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() == 2 && parts[0] == "v1" && parts[1] == "runs" {
        return Some(match request.method.as_str() {
            "GET" => runs_list(state, request, stream),
            "POST" => runs_create(state, request, stream),
            _ => not_found(stream, &request.path),
        });
    }
    if parts.len() < 3 || parts[0] != "v1" || parts[1] != "runs" {
        return None;
    }
    Some(run_item_route(state, request, stream, parts))
}

fn run_item_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), String> {
    let run_id = parts[2];
    if parts.len() == 3 {
        return match request.method.as_str() {
            "GET" => stream::respond_run(state, stream, run_id, 200),
            _ => not_found(stream, &request.path),
        };
    }
    if parts.len() == 4 {
        return match (request.method.as_str(), parts[3]) {
            ("POST", "cancel") => runs_cancel(state, run_id, stream),
            ("GET", "events") => stream::runs_events(state, request, run_id, stream),
            ("GET", "detail") => stream::runs_detail(state, run_id, stream),
            ("GET", "transcript") => stream::runs_transcript(state, request, run_id, stream),
            ("GET", "export") => super::export::run_export(state, request, run_id, stream),
            _ => not_found(stream, &request.path),
        };
    }
    not_found(stream, &request.path)
}

fn lifecycle_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() == 2 && parts[0] == "v1" && parts[1] == "approvals" {
        return Some(match request.method.as_str() {
            "GET" => approvals::list(state, request, stream),
            _ => not_found(stream, &request.path),
        });
    }
    if parts.len() >= 3 && parts[0] == "v1" && parts[1] == "approvals" {
        let approval_id = parts[2];
        if parts.len() == 3 {
            return Some(match request.method.as_str() {
                "GET" => approvals::get(state, approval_id, request, stream),
                _ => not_found(stream, &request.path),
            });
        }
        if parts.len() == 4 && parts[3] == "decision" && request.method == "POST" {
            return Some(approvals::decide(state, approval_id, request, stream));
        }
        if parts.len() == 4 && parts[3] == "screenshot" && request.method == "GET" {
            return Some(approvals::screenshot(state, approval_id, stream));
        }
    }
    if parts.len() == 2 && parts[0] == "v1" && parts[1] == "standing-rules" {
        return Some(rules::collection(state, request, stream));
    }
    if parts.len() == 3 && parts[0] == "v1" && parts[1] == "standing-rules" {
        return Some(rules::rule(state, parts[2], request, stream));
    }
    if parts.len() == 4 && parts[0] == "v1" && parts[1] == "standing-rules" && parts[3] == "revoke"
    {
        return Some(rules::revoke(state, parts[2], request, stream));
    }
    None
}

fn daemon_status(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let supervisor = supervisor(state)?;
    let view = status::to_json(&supervisor.status());
    respond(stream, 200, &view);
    Ok(())
}

fn daemon_start(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let outcome = {
        let mut supervisor = supervisor(state)?;
        supervisor.start()
    };
    match outcome {
        Ok(_) => daemon_status(state, stream),
        Err(SupervisorError::AlreadyRunning) => {
            respond_problem(
                stream,
                409,
                Problem::new("already_running", "the engine is already running"),
            );
            Ok(())
        }
        Err(error) => {
            respond_problem(
                stream,
                502,
                Problem::new("start_failed", error.to_string()).retryable(true),
            );
            Ok(())
        }
    }
}

fn daemon_stop(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let outcome = {
        let mut supervisor = supervisor(state)?;
        supervisor.stop()
    };
    match outcome {
        Ok(_) => daemon_status(state, stream),
        Err(error) => {
            respond_problem(
                stream,
                502,
                Problem::new("stop_failed", error.to_string()).retryable(true),
            );
            Ok(())
        }
    }
}

fn daemon_shutdown(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let outcome = {
        let mut supervisor = supervisor(state)?;
        supervisor.stop()
    };
    if let Err(error) = outcome {
        respond_problem(
            stream,
            502,
            Problem::new("stop_failed", error.to_string()).retryable(true),
        );
        return Ok(());
    }
    respond(
        stream,
        200,
        &Json::object(vec![("stopped", Json::from(true))]),
    );
    state.request_stop();
    Ok(())
}

fn runs_list(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let limit = match request.query_u32("limit", 50) {
        Ok(limit) => limit.clamp(1, 200) as usize,
        Err(message) => {
            respond_problem(stream, 400, Problem::new("bad_query", message));
            return Ok(());
        }
    };
    let filter = request.query_value("state");
    let store = store(state)?;
    let runs = match store.runs_page(filter, limit) {
        Ok(runs) => runs,
        Err(error) => return fail(stream, error.to_string()),
    };
    let values: Vec<Json> = runs.into_iter().map(|run| run.to_json()).collect();
    respond(stream, 200, &Json::Array(values));
    Ok(())
}

fn runs_create(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let create = match super::create::parse(request) {
        Ok(value) => value,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    let key = create.key.clone();
    if let Some(run_id) = super::lock(&state.idempotency).get(&key).cloned() {
        return stream::respond_run(state, stream, &run_id, 201);
    }
    match super::create::start(state, create) {
        Ok(run_id) => {
            super::lock(&state.idempotency).insert(key, run_id.clone());
            stream::respond_run(state, stream, &run_id, 201)
        }
        Err((status, problem)) => {
            respond_problem(stream, status, problem);
            Ok(())
        }
    }
}

fn runs_cancel(
    state: &Arc<ChannelState>,
    run_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let Some(detail) = stream::detail(state, run_id)? else {
        respond_problem(stream, 404, Problem::new("run_not_found", "run not found"));
        return Ok(());
    };
    if detail.run.terminal {
        respond_problem(
            stream,
            409,
            Problem::new("run_terminal", "the run has already ended"),
        );
        return Ok(());
    }
    let cancelled = {
        let supervisor = supervisor(state)?;
        supervisor.cancel_run(run_id)
    };
    if let Err(error) = cancelled {
        respond_problem(
            stream,
            502,
            Problem::new("cancel_failed", error.to_string()).retryable(true),
        );
        return Ok(());
    }
    state.mcp.close_all();
    let value = replace(detail.run.to_json(), "state", Json::string("cancelling"));
    let value = replace(value, "terminal", Json::from(false));
    respond(stream, 202, &value);
    Ok(())
}

pub(super) fn supervisor(
    state: &Arc<ChannelState>,
) -> Result<std::sync::MutexGuard<'_, Supervisor>, String> {
    state
        .supervisor
        .lock()
        .map_err(|error| format!("the supervisor is unavailable: {error}"))
}

pub(super) fn store(state: &Arc<ChannelState>) -> Result<Arc<crate::store::Store>, String> {
    Ok(Arc::clone(&state.store))
}

pub(super) fn respond(stream: &mut TcpStream, status: u16, value: &Json) {
    if let Err(error) = http::respond_json(stream, status, value) {
        eprintln!("hutch channel: cannot write the response: {error}");
    }
}

pub(super) fn respond_problem(stream: &mut TcpStream, status: u16, problem: Problem) {
    respond(stream, status, &problem.to_json());
}

pub(super) fn fail(stream: &mut TcpStream, message: String) -> Result<(), String> {
    respond_problem(
        stream,
        502,
        Problem::new("backend_error", message).retryable(true),
    );
    Ok(())
}

fn not_found(stream: &mut TcpStream, path: &str) -> Result<(), String> {
    respond_problem(
        stream,
        404,
        Problem::new("not_found", format!("no route for {path}")),
    );
    Ok(())
}

fn replace(value: Json, key: &str, replacement: Json) -> Json {
    let Json::Object(mut entries) = value else {
        return value;
    };
    if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
        entry.1 = replacement;
    } else {
        entries.push((key.to_string(), replacement));
    }
    Json::Object(entries)
}
