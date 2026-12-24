use std::net::TcpStream;
use std::sync::Arc;

use crate::exports::{self, ExportError, ExportRequest, SessionInfo};

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts != ["v1", "exports", "transcript"] {
        return None;
    }
    Some(match request.method.as_str() {
        "POST" => transcript(state, request, stream),
        _ => method_not_allowed(stream, "use POST for /v1/exports/transcript"),
    })
}

pub(super) fn run_export(
    state: &Arc<ChannelState>,
    request: &http::Request,
    run_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method != "GET" {
        return method_not_allowed(stream, "use GET for a run export");
    }
    let mut export_request =
        match exports::parse_query_request(request.query_value("format"), run_id) {
            Ok(value) => value,
            Err(error) => return respond_error(stream, error),
        };
    if let Ok(Some(detail)) = state.store.run(run_id) {
        export_request.session = SessionInfo::from_run(&detail.run);
    }
    perform(state, stream, &export_request)
}

fn transcript(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => {
            routes::respond_problem(stream, 400, Problem::new("invalid_json", error.to_string()));
            return Ok(());
        }
    };
    let export_request = match exports::parse_request(&body) {
        Ok(value) => value,
        Err(error) => return respond_error(stream, error),
    };
    perform(state, stream, &export_request)
}

fn perform(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    request: &ExportRequest,
) -> Result<(), String> {
    let scrubber = {
        let supervisor = routes::supervisor(state)?;
        supervisor.scrubber()
    };
    let cap = state.policy.files().config.caps.per_run_usd;
    let exported_at = crate::time::now_rfc3339();
    match exports::export(
        &state.store,
        Some(&state.private),
        &scrubber,
        request,
        cap,
        &exported_at,
    ) {
        Ok(outcome) => {
            routes::respond(stream, 200, &outcome.to_json());
            Ok(())
        }
        Err(error) => respond_error(stream, error),
    }
}

fn respond_error(stream: &mut TcpStream, error: ExportError) -> Result<(), String> {
    let mut problem = Problem::new(error.code, error.message).retryable(error.retryable);
    if let Some(details) = error.details {
        problem = problem.with_details(details);
    }
    routes::respond_problem(stream, error.status, problem);
    Ok(())
}

fn method_not_allowed(stream: &mut TcpStream, message: &str) -> Result<(), String> {
    routes::respond_problem(
        stream,
        405,
        Problem::new("method_not_allowed", message.to_string()),
    );
    Ok(())
}
