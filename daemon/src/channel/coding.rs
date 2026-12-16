use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::supervisor::coding::{CodingError, CodingStart};

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "coding" {
        return None;
    }
    if parts.len() == 3 && parts[2] == "runs" {
        return Some(collection(state, request, stream));
    }
    if parts.len() == 5 && parts[2] == "runs" && parts[4] == "diff" {
        return Some(diff(state, request, stream, parts[3]));
    }
    if parts.len() == 6 && parts[2] == "runs" && parts[4] == "diff" {
        return Some(action(state, request, stream, parts[3], parts[5]));
    }
    Some(not_found(stream, &request.path))
}

fn collection(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method != "POST" {
        return method_not_allowed(stream);
    }
    if let Some(active) = state.active_run() {
        return fail(
            stream,
            409,
            Problem::new("run_active", format!("run {active} is still active")),
        );
    }
    let Some(key) = idempotency_key(request) else {
        return fail(
            stream,
            400,
            Problem::new("idempotency_key_required", "Idempotency-Key is required"),
        );
    };
    let map_key = format!("coding:{key}");
    if let Some(run_id) = super::lock(&state.idempotency).get(&map_key).cloned() {
        return respond_run(state, stream, &run_id, 201);
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error.to_string())),
    };
    if let Err(problem) = private_refusal(&body) {
        return fail(stream, 400, problem);
    }
    let start = match parse_start(&body) {
        Ok(start) => start,
        Err(problem) => return fail(stream, 400, problem),
    };
    let started = {
        let supervisor = routes::supervisor(state)?;
        supervisor.coding_start(start)
    };
    match started {
        Ok(run) => {
            let run_id = run
                .get("id")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string();
            super::lock(&state.idempotency).insert(map_key, run_id.clone());
            state.set_active(&run_id);
            routes::respond(stream, 201, &run);
            Ok(())
        }
        Err(error) => coding_error(stream, error),
    }
}

fn diff(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    run_id: &str,
) -> Result<(), String> {
    if request.method != "GET" {
        return method_not_allowed(stream);
    }
    let outcome = {
        let supervisor = routes::supervisor(state)?;
        supervisor.coding_diff(run_id)
    };
    match outcome {
        Ok(Some(artifact)) => {
            routes::respond(stream, 200, &artifact);
            Ok(())
        }
        Ok(None) => fail(
            stream,
            404,
            Problem::new("diff_not_found", "no coding diff artifact for this run"),
        ),
        Err(error) => coding_error(stream, error),
    }
}

fn action(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    run_id: &str,
    verb: &str,
) -> Result<(), String> {
    if request.method != "POST" {
        return method_not_allowed(stream);
    }
    let outcome = {
        let supervisor = routes::supervisor(state)?;
        match verb {
            "apply" => supervisor.coding_apply(run_id),
            "discard" => supervisor.coding_discard(run_id),
            _ => {
                return fail(
                    stream,
                    404,
                    Problem::new("not_found", format!("no coding route for {verb}")),
                );
            }
        }
    };
    match outcome {
        Ok(artifact) => {
            routes::respond(stream, 200, &artifact);
            Ok(())
        }
        Err(error) => coding_error(stream, error),
    }
}

fn respond_run(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    run_id: &str,
    status: u16,
) -> Result<(), String> {
    let store = routes::store(state)?;
    let Some(detail) = store.run(run_id).map_err(|error| error.to_string())? else {
        return fail(stream, 404, Problem::new("run_not_found", "run not found"));
    };
    routes::respond(stream, status, &detail.run.to_json());
    Ok(())
}

fn private_refusal(body: &Json) -> Result<(), Problem> {
    match body.get("private") {
        Some(Json::Bool(true)) => Err(Problem::new(
            "private_not_supported",
            "coding runs save a diff artifact and cannot be private",
        )),
        Some(Json::Bool(false)) | None => Ok(()),
        Some(_) => Err(Problem::new(
            "invalid_private_flag",
            "private must be a boolean",
        )),
    }
}

fn parse_start(body: &Json) -> Result<CodingStart, Problem> {
    let prompt = required_text(body, "prompt")?;
    let bot_id = required_text(body, "bot_id")?;
    let chat_id = required_text(body, "chat_id")?;
    Ok(CodingStart {
        prompt,
        bot_id,
        chat_id,
    })
}

fn required_text(body: &Json, key: &str) -> Result<String, Problem> {
    body.get(key)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| Problem::new("prompt_required", format!("{key} is required")))
}

fn idempotency_key(request: &http::Request) -> Option<String> {
    let key = request.header("idempotency-key")?;
    if key.len() < 8 {
        return None;
    }
    Some(key.to_string())
}

fn coding_error(stream: &mut TcpStream, error: CodingError) -> Result<(), String> {
    let status = match error.code {
        "run_active" | "config_missing" | "config_invalid" | "config_not_asking" => 409,
        "not_found" => 404,
        "invalid_request" | "unknown_bot" | "workspace_missing" => 400,
        _ => 502,
    };
    let problem = Problem::new(error.code, error.message).retryable(status == 502);
    fail(stream, status, problem)
}

fn method_not_allowed(stream: &mut TcpStream) -> Result<(), String> {
    fail(
        stream,
        405,
        Problem::new("method_not_allowed", "method not allowed for this route"),
    )
}

fn not_found(stream: &mut TcpStream, path: &str) -> Result<(), String> {
    fail(
        stream,
        404,
        Problem::new("not_found", format!("no route for {path}")),
    )
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    routes::respond_problem(stream, status, problem);
    Ok(())
}
