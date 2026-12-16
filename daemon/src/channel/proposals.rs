use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() == 2 && parts[0] == "v1" && parts[1] == "proposals" {
        return Some(match request.method.as_str() {
            "POST" => submit(state, request, stream, None),
            _ => method_not_allowed(stream, "use POST for /v1/proposals"),
        });
    }
    if parts.len() == 4 && parts[0] == "v1" && parts[1] == "runs" && parts[3] == "proposals" {
        return Some(match request.method.as_str() {
            "POST" => submit(state, request, stream, Some(parts[2])),
            _ => method_not_allowed(stream, "use POST for a run proposal"),
        });
    }
    None
}

fn submit(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    path_run_id: Option<&str>,
) -> Result<(), String> {
    let body = match prepare_body(request, path_run_id) {
        Ok(body) => body,
        Err(problem) => {
            routes::respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    let outcome = {
        let supervisor = routes::supervisor(state)?;
        supervisor.submit_proposal(&body)
    };
    respond_outcome(stream, outcome)
}

fn prepare_body(request: &http::Request, path_run_id: Option<&str>) -> Result<Json, Problem> {
    let body = request
        .json()
        .map_err(|error| Problem::new("invalid_json", error.to_string()))?;
    with_run_id(body, path_run_id)
}

fn respond_outcome(
    stream: &mut TcpStream,
    outcome: Result<Json, crate::proposals::ProposalError>,
) -> Result<(), String> {
    match outcome {
        Ok(view) => {
            routes::respond(stream, 201, &view);
            Ok(())
        }
        Err(error) => {
            let status = error.status();
            routes::respond_problem(
                stream,
                status,
                Problem::new(error.code, error.message).retryable(status >= 500),
            );
            Ok(())
        }
    }
}

fn with_run_id(body: Json, path_run_id: Option<&str>) -> Result<Json, Problem> {
    let Some(run_id) = path_run_id else {
        return Ok(body);
    };
    let Json::Object(mut entries) = body else {
        return Err(Problem::new(
            "invalid_proposal",
            "the body must be an object",
        ));
    };
    if let Some((_, existing)) = entries.iter().find(|(key, _)| key == "run_id") {
        if existing.as_str() != Some(run_id) {
            return Err(Problem::new(
                "invalid_proposal",
                "the body run_id does not match the path run_id",
            ));
        }
    } else {
        entries.push(("run_id".to_string(), Json::string(run_id)));
    }
    Ok(Json::Object(entries))
}

fn method_not_allowed(stream: &mut TcpStream, message: &str) -> Result<(), String> {
    routes::respond_problem(stream, 405, Problem::new("method_not_allowed", message));
    Ok(())
}
