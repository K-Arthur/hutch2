//! `/v1/coding/sessions` routes.

use std::net::TcpStream;
use std::sync::Arc;

use crate::channel::routes::stream;
use crate::channel::{ChannelState, http};
use crate::coding::CreateSessionRequest;
use crate::json::Json;

use super::{
    cached_response, fail_coding, fail_problem, json_body, method_not_allowed, not_found,
    reject_unknown, remember_response, required_text, respond,
};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), ()> {
    match (parts.len(), request.method.as_str()) {
        (3, "GET") => list(state, request, stream),
        (3, "POST") => create(state, request, stream),
        (4, "GET") => show(state, stream, parts[3]),
        (5, "GET") => get_action(state, request, stream, parts[3], parts[4]),
        (5, "POST") => post_action(state, request, stream, parts[3], parts[4]),
        (3..=5, _) => {
            method_not_allowed(stream);
            Ok(())
        }
        _ => {
            not_found(stream, &request.path);
            Ok(())
        }
    }
}

fn list(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), ()> {
    let workspace_id = request.query_value("workspace_id");
    respond(
        stream,
        200,
        &state.coding.workspace.sessions_json(workspace_id),
    );
    Ok(())
}

fn create(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), ()> {
    if let Some(value) = cached_response(state, request, "coding-session-create") {
        respond(stream, 201, &value);
        return Ok(());
    }
    let body = json_body(request, stream)?;
    let parsed = match CreateSessionRequest::parse(&body) {
        Ok(parsed) => parsed,
        Err(error) => {
            fail_coding(stream, error);
            return Ok(());
        }
    };
    match state.coding.workspace.create_session(parsed) {
        Ok(value) => {
            remember_response(state, request, "coding-session-create", &value);
            respond(stream, 201, &value);
        }
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn show(state: &Arc<ChannelState>, stream: &mut TcpStream, id: &str) -> Result<(), ()> {
    match state.coding.workspace.session_view(id) {
        Ok(value) => respond(stream, 200, &value),
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn get_action(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
    action: &str,
) -> Result<(), ()> {
    match action {
        "events" => events(state, request, stream, id),
        "changes" => {
            match state.coding.workspace.session_changes(id) {
                Ok(value) => respond(stream, 200, &value),
                Err(error) => fail_coding(stream, error),
            }
            Ok(())
        }
        "checks" => {
            match state.coding.workspace.session_checks_latest(id) {
                Ok(value) => respond(stream, 200, &value),
                Err(error) => fail_coding(stream, error),
            }
            Ok(())
        }
        _ => {
            not_found(stream, &request.path);
            Ok(())
        }
    }
}

fn post_action(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
    action: &str,
) -> Result<(), ()> {
    match action {
        "resume" => match state.coding.workspace.resume_session(id) {
            Ok(value) => respond(stream, 200, &value),
            Err(error) => fail_coding(stream, error),
        },
        "mode" => mode(state, request, stream, id)?,
        "messages" => message(state, request, stream, id)?,
        "cancel" => match state.coding.workspace.cancel_session(id) {
            Ok(value) => respond(stream, 202, &value),
            Err(error) => fail_coding(stream, error),
        },
        "checks" => checks(state, request, stream, id)?,
        _ => not_found(stream, &request.path),
    }
    Ok(())
}

fn mode(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), ()> {
    let body = json_body(request, stream)?;
    if let Err(problem) = reject_unknown(&body, &["mode"]) {
        crate::channel::routes::respond_problem(stream, 400, problem);
        return Ok(());
    }
    let mode = required_text(&body, "mode", stream)?;
    match state.coding.workspace.set_session_mode(id, &mode) {
        Ok(value) => respond(stream, 200, &value),
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn message(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), ()> {
    let scope = format!("coding-session-message:{id}");
    if let Some(value) = cached_response(state, request, &scope) {
        respond(stream, 202, &value);
        return Ok(());
    }
    let body = json_body(request, stream)?;
    if let Err(problem) = reject_unknown(&body, &["prompt"]) {
        crate::channel::routes::respond_problem(stream, 400, problem);
        return Ok(());
    }
    let prompt = required_text(&body, "prompt", stream)?;
    match state.coding.workspace.send_message(id, &prompt) {
        Ok(value) => {
            remember_response(state, request, &scope, &value);
            respond(stream, 202, &value);
        }
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn checks(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), ()> {
    let scope = format!("coding-session-checks:{id}");
    if let Some(value) = cached_response(state, request, &scope) {
        respond(stream, 202, &value);
        return Ok(());
    }
    match state.coding.workspace.start_checks(id) {
        Ok(value) => {
            let available = value
                .get("available")
                .and_then(Json::as_bool)
                .unwrap_or(false);
            if available {
                remember_response(state, request, &scope, &value);
                respond(stream, 202, &value);
            } else {
                respond(stream, 200, &value);
            }
        }
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn events(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), ()> {
    let run_id = match state.coding.workspace.session_last_run(id) {
        Ok(Some(run_id)) => run_id,
        Ok(None) => {
            fail_problem(
                stream,
                404,
                "run_not_found",
                "this coding session has no run to stream yet",
            );
            return Ok(());
        }
        Err(error) => {
            fail_coding(stream, error);
            return Ok(());
        }
    };
    let _ = stream::runs_events(state, request, &run_id, stream);
    Ok(())
}
