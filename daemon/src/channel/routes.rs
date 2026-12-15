use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::json::Json;
use crate::supervisor::{PromptTurn, RunState, Supervisor, SupervisorError};

use super::problem::Problem;
use super::{ChannelState, http, status};

mod approvals;
mod rules;
mod stream;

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
    if parts.len() == 3 && parts[0] == "v1" && parts[1] == "daemon" {
        return match (request.method.as_str(), parts[2]) {
            ("GET", "status") => daemon_status(state, stream),
            ("POST", "start") => daemon_start(state, stream),
            ("POST", "stop") => daemon_stop(state, stream),
            ("POST", "shutdown") => daemon_shutdown(state, stream),
            _ => not_found(stream, &request.path),
        };
    }
    if let Some(result) = lifecycle_route(state, request, stream, &parts) {
        return result;
    }
    if parts.len() == 3 && parts[0] == "v1" && parts[1] == "policy" && parts[2] == "caps" {
        return super::caps::route(state, request, stream);
    }
    if parts.len() == 2 && parts[0] == "v1" && parts[1] == "runs" {
        return match request.method.as_str() {
            "GET" => runs_list(state, request, stream),
            "POST" => runs_create(state, request, stream),
            _ => not_found(stream, &request.path),
        };
    }
    if parts.len() >= 3 && parts[0] == "v1" && parts[1] == "runs" {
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
                _ => not_found(stream, &request.path),
            };
        }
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
    {
        let mut supervisor = supervisor(state)?;
        if let Err(error) = supervisor.stop() {
            eprintln!("hutch channel: shutdown stop failed: {error}");
        }
    }
    respond(
        stream,
        200,
        &Json::object(vec![("stopped", Json::from(true))]),
    );
    state.stop.store(true, Ordering::SeqCst);
    state.hub.stop();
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
    let runs = match store.runs() {
        Ok(runs) => runs,
        Err(error) => return fail(stream, error.to_string()),
    };
    let values: Vec<Json> = runs
        .into_iter()
        .filter(|run| filter.is_none_or(|wanted| run.state == wanted))
        .take(limit)
        .map(|run| run.to_json())
        .collect();
    respond(stream, 200, &Json::Array(values));
    Ok(())
}

fn runs_create(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let (key, prompt, bot_id) = match create_request(request) {
        Ok(value) => value,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    if let Some(run_id) = super::lock(&state.idempotency).get(&key).cloned() {
        return stream::respond_run(state, stream, &run_id, 201);
    }
    match start_run(state, &prompt, &bot_id) {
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

fn create_request(request: &http::Request) -> Result<(String, String, String), Problem> {
    let Some(key) = request.header("idempotency-key") else {
        return Err(Problem::new(
            "idempotency_key_required",
            "Idempotency-Key is required",
        ));
    };
    if key.len() < 8 {
        return Err(Problem::new(
            "idempotency_key_invalid",
            "Idempotency-Key must be at least 8 characters",
        ));
    }
    let body = request
        .json()
        .map_err(|error| Problem::new("invalid_json", error.to_string()))?;
    let Some(prompt) = body.get("prompt").and_then(Json::as_str).map(str::trim) else {
        return Err(Problem::new("prompt_required", "prompt is required"));
    };
    if prompt.is_empty() {
        return Err(Problem::new("prompt_empty", "prompt must not be empty"));
    }
    let bot_id = body
        .get("bot_id")
        .and_then(Json::as_str)
        .unwrap_or("default")
        .to_string();
    Ok((key.to_string(), prompt.to_string(), bot_id))
}

fn start_run(
    state: &Arc<ChannelState>,
    prompt: &str,
    bot_id: &str,
) -> Result<String, (u16, Problem)> {
    if let Some(active) = state.active_run() {
        return Err((
            409,
            Problem::new("run_active", format!("run {active} is still active")),
        ));
    }
    let mut turn = PromptTurn::new(prompt);
    turn.bot_id = bot_id.to_string();
    turn.provider = state.provider.clone();
    turn.model = state.model.clone();
    let run = {
        let mut supervisor = supervisor(state).map_err(backend)?;
        match supervisor.begin_run(turn) {
            Ok(run) => run,
            Err(SupervisorError::NotReady { state: daemon }) => {
                return Err((
                    409,
                    Problem::new(
                        "engine_not_ready",
                        format!("the engine is {}", daemon.as_str()),
                    ),
                ));
            }
            Err(error) => return Err(backend(error.to_string())),
        }
    };
    let Some(session) = run.session_id.clone() else {
        if let Ok(supervisor) = supervisor(state) {
            supervisor.finish_run(&run.run_id, RunState::Failed);
        }
        return Err(backend("session/new returned no sessionId".to_string()));
    };
    state.ingest.register(&run.run_id, &session);
    state.set_active(&run.run_id);
    let started = {
        let supervisor = supervisor(state).map_err(backend)?;
        supervisor.prompt(&run.run_id, prompt)
    };
    if let Err(error) = started {
        if let Ok(supervisor) = supervisor(state) {
            supervisor.finish_run(&run.run_id, RunState::Failed);
        }
        state.clear_active(&run.run_id);
        return Err(backend(error.to_string()));
    }
    Ok(run.run_id)
}

fn backend(message: String) -> (u16, Problem) {
    (502, Problem::new("backend_error", message).retryable(true))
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
    let supervisor = supervisor(state)?;
    Ok(supervisor.store())
}

pub(super) fn respond(stream: &mut TcpStream, status: u16, value: &Json) {
    let _ = http::respond_json(stream, status, value);
}

pub(super) fn respond_problem(stream: &mut TcpStream, status: u16, problem: Problem) {
    let _ = http::respond_json(stream, status, &problem.to_json());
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
