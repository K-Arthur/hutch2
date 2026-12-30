//! `/v1/media/*` bearer-gated routes: project CRUD, timeline ops, analysis,
//! render jobs, verification, agent tools and SSE progress streams.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::media::RouteError;

use super::problem::Problem;
use super::{ChannelState, http, media_stream, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "media" {
        return None;
    }
    Some(dispatch(state, request, stream, &parts[2..]))
}

fn dispatch(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Result<(), String> {
    if let Some(result) = simple_route(state, request, stream, rest) {
        return result;
    }
    if let Some(result) = super::media_generation::route(state, request, stream, rest) {
        return result;
    }
    if let Some(result) = super::media_assistant::route_extended(state, request, stream, rest) {
        return result;
    }
    if let Some(result) = project_route(state, request, stream, rest) {
        return result;
    }
    if let Some(result) = job_route(state, request, stream, rest) {
        return result;
    }
    match method_allowed(rest) {
        Some(_) => {
            problem(
                stream,
                405,
                "method_not_allowed",
                format!(
                    "method {} is not allowed for {}",
                    request.method, request.path
                ),
            );
            Ok(())
        }
        None => {
            problem(
                stream,
                404,
                "not_found",
                format!("no media route for {}", request.path),
            );
            Ok(())
        }
    }
}

fn simple_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    let method = request.method.as_str();
    match (method, rest) {
        ("GET", ["status"]) => Some(respond(stream, 200, state.media.status())),
        ("GET", ["capabilities"]) => Some(finish(stream, 200, state.media.capabilities())),
        ("GET", ["tools"]) => Some(respond(stream, 200, crate::media::catalog())),
        ("POST", ["tools", name]) => {
            let body = match parse_body(request, true) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            Some(finish(stream, 200, state.media.call_tool(name, &body)))
        }
        ("POST", ["probe"]) => {
            let body = match parse_body(request, false) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            Some(finish(stream, 200, state.media.probe(&body)))
        }
        ("POST", ["analyze"]) => {
            let body = match parse_body(request, false) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            Some(finish(stream, 200, state.media.analyze(&body)))
        }
        ("POST", ["verify"]) => {
            let body = match parse_body(request, false) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            Some(finish(stream, 200, state.media.verify_path(&body)))
        }
        ("POST", ["thumbnail"]) => {
            let body = match parse_body(request, false) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            Some(finish(stream, 200, state.media.thumbnail(&body)))
        }
        ("POST", ["otio", "import"]) => {
            let body = match parse_body(request, false) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            Some(finish(stream, 201, state.media.import_otio(&body)))
        }
        _ => None,
    }
}

fn project_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    if rest.first() != Some(&"projects") {
        return None;
    }
    if rest.len() == 1 {
        return Some(project_collection(state, request, stream));
    }
    let method = request.method.as_str();
    let project_id = rest[1];
    match (method, &rest[2..]) {
        ("GET", []) => Some(finish(stream, 200, state.media.project_get(project_id))),
        ("GET", ["otio"]) => Some(finish(stream, 200, state.media.otio_export(project_id))),
        ("POST", ["ops"]) => {
            let body = match parse_body(request, false) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            Some(finish(
                stream,
                200,
                state.media.project_op(project_id, &body),
            ))
        }
        ("POST", ["undo"]) => {
            let body = match parse_body(request, true) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            Some(finish(
                stream,
                200,
                state.media.project_undo(project_id, &body),
            ))
        }
        ("POST", ["render"]) => {
            let body = match parse_body(request, true) {
                Ok(body) => body,
                Err(error) => return Some(report(stream, error)),
            };
            let key = request.header("idempotency-key").map(str::to_string);
            Some(finish(
                stream,
                202,
                state.media.submit_render(project_id, &body, key),
            ))
        }
        _ => None,
    }
}

fn job_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    let method = request.method.as_str();
    if rest == ["events"] && method == "GET" {
        return Some(media_stream::global_events(state, request, stream));
    }
    if rest.first() != Some(&"jobs") {
        return None;
    }
    if rest.len() == 1 {
        return Some(match method {
            "GET" => respond(stream, 200, state.media.list_jobs()),
            _ => {
                problem(stream, 405, "method_not_allowed", "GET required");
                Ok(())
            }
        });
    }
    let job_id = rest[1];
    match (method, &rest[2..]) {
        ("GET", []) => Some(finish(stream, 200, state.media.job_snapshot(job_id))),
        ("POST", ["cancel"]) => match state.media.cancel_job(job_id) {
            Ok((status, snapshot)) => Some(respond(stream, status, snapshot)),
            Err(error) => Some(report(stream, error)),
        },
        ("GET", ["verify"]) => Some(finish(stream, 200, job_verification(state, job_id))),
        ("GET", ["events"]) => Some(media_stream::job_events(state, request, stream, job_id)),
        _ => None,
    }
}

fn job_verification(state: &Arc<ChannelState>, job_id: &str) -> Result<Json, RouteError> {
    let snapshot = state.media.job_snapshot(job_id)?;
    let state_name = snapshot.get("state").and_then(Json::as_str).unwrap_or("");
    if !matches!(state_name, "completed" | "failed" | "cancelled") {
        return Err((
            409,
            "job_not_terminal".to_string(),
            format!("job {job_id} has not finished yet"),
        ));
    }
    match snapshot.get("verification") {
        Some(value) if !matches!(value, Json::Null) => Ok(value.clone()),
        _ => Err((
            409,
            "verification_unavailable".to_string(),
            format!("job {job_id} has no verification report"),
        )),
    }
}

pub(super) fn parse_body(request: &http::Request, allow_empty: bool) -> Result<Json, RouteError> {
    if request.body.is_empty() {
        return if allow_empty {
            Ok(Json::object(vec![]))
        } else {
            Err((
                400,
                "invalid_json".to_string(),
                "request body is required".to_string(),
            ))
        };
    }
    let value = request
        .json()
        .map_err(|error| (400, "invalid_json".to_string(), error.to_string()))?;
    if value.as_object().is_none() {
        return Err((
            400,
            "invalid_json".to_string(),
            "request body must be a JSON object".to_string(),
        ));
    }
    Ok(value)
}

pub(super) fn finish(
    stream: &mut TcpStream,
    status: u16,
    result: Result<Json, RouteError>,
) -> Result<(), String> {
    match result {
        Ok(value) => respond(stream, status, value),
        Err(error) => report(stream, error),
    }
}

pub(super) fn report(stream: &mut TcpStream, error: RouteError) -> Result<(), String> {
    problem(stream, error.0, &error.1, error.2);
    Ok(())
}

pub(super) fn respond(stream: &mut TcpStream, status: u16, value: Json) -> Result<(), String> {
    routes::respond(stream, status, &value);
    Ok(())
}

pub(super) fn problem(stream: &mut TcpStream, status: u16, code: &str, message: impl Into<String>) {
    routes::respond_problem(stream, status, Problem::new(code, message));
}

fn method_allowed(rest: &[&str]) -> Option<()> {
    let known = matches!(
        rest,
        ["status"]
            | ["capabilities"]
            | ["preflight"]
            | ["style-profiles"]
            | ["style-profiles", "analyze"]
            | ["style-profiles", _]
            | ["style-profiles", _, "confirm"]
            | ["ingest", "normalize-vfr"]
            | ["ingest", "sync-multicam"]
            | ["ingest", "match-script"]
            | ["edit-plans"]
            | ["edit-plans", _]
            | ["edit-plans", _, "approve"]
            | ["edit-plans", _, "revise"]
            | ["edit-plans", _, "cut-and-render"]
            | ["delivery-check"]
            | ["qc", _]
            | ["qc", _, "resolve"]
            | ["tools"]
            | ["tools", _]
            | ["probe"]
            | ["analyze"]
            | ["verify"]
            | ["thumbnail"]
            | ["projects"]
            | ["projects", _]
            | ["projects", _, "otio"]
            | ["projects", _, "export-nle"]
            | ["projects", _, "ops"]
            | ["projects", _, "undo"]
            | ["projects", _, "render"]
            | ["jobs"]
            | ["jobs", _]
            | ["jobs", _, "cancel"]
            | ["jobs", _, "verify"]
            | ["jobs", _, "events"]
            | ["events"]
            | ["otio", "import"]
    );
    known.then_some(())
}

fn project_collection(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    match request.method.as_str() {
        "GET" => finish(stream, 200, state.media.project_list()),
        "POST" => {
            let body = match parse_body(request, false) {
                Ok(body) => body,
                Err(error) => return report(stream, error),
            };
            finish(stream, 201, state.media.create_project(&body))
        }
        _ => {
            problem(stream, 405, "method_not_allowed", "GET or POST required");
            Ok(())
        }
    }
}
