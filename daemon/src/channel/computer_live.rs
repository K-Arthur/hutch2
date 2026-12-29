//! Session controller, live view and person input for one assistant's
//! browser (C1 1.19.0). Every route is behind the daemon bearer token; the
//! agent bridge offers none of them. Frames are relayed only while a panel
//! is subscribed and are never stored.

use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use crate::bots::config::validate_bot_id;
use crate::json::Json;

use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};
use super::{ChannelState, sse};

const KEEP_ALIVE: Duration = Duration::from_secs(15);

fn fail(
    stream: &mut TcpStream,
    status: u16,
    code: &str,
    message: impl Into<String>,
) -> Result<(), String> {
    respond_problem(stream, status, Problem::new(code, message));
    Ok(())
}

/// The session-control routes: controller moves, person input and the live
/// SSE view. Other methods answer 405.
pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    agent: &str,
    action: &str,
    stream: &mut TcpStream,
) -> Option<Result<(), String>> {
    match (request.method.as_str(), action) {
        ("POST", "takeover" | "handback" | "pause" | "resume") => {
            Some(transition(state, agent, action, stream))
        }
        ("POST", "input") => Some(input(state, request, agent, stream)),
        ("GET", "live") => Some(live(state, agent, stream)),
        _ if matches!(
            action,
            "takeover" | "handback" | "pause" | "resume" | "input" | "live"
        ) =>
        {
            Some(fail(
                stream,
                405,
                "method_not_allowed",
                "use POST for controller actions or GET for the live view",
            ))
        }
        _ => None,
    }
}

/// `POST /v1/computer/sessions/{agent}/{takeover|handback|pause|resume}`.
pub(super) fn transition(
    state: &Arc<ChannelState>,
    agent: &str,
    action: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if validate_bot_id(agent).is_err() {
        return fail(stream, 400, "invalid_agent_id", "not an assistant id");
    }
    let outcome = match action {
        "takeover" => state.computer.takeover(agent),
        "handback" => state.computer.handback(agent),
        "pause" => state.computer.pause(agent),
        "resume" => state.computer.resume(agent),
        _ => Err((
            404,
            "not_found".to_string(),
            "no such session action".to_string(),
        )),
    };
    match outcome {
        Ok(view) => {
            respond(stream, 200, &view);
            Ok(())
        }
        Err((status, code, message)) => fail(stream, status, &code, message),
    }
}

/// `POST /v1/computer/sessions/{agent}/input`: one mouse or keyboard event
/// from the person's live view while they have control.
pub(super) fn input(
    state: &Arc<ChannelState>,
    request: &Request,
    agent: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if validate_bot_id(agent).is_err() {
        return fail(stream, 400, "invalid_agent_id", "not an assistant id");
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, "invalid_json", error.to_string()),
    };
    if body.as_object().is_none() {
        return fail(stream, 400, "invalid_body", "send an object");
    }
    match state.computer.send_input(agent, body) {
        Ok(view) => {
            respond(stream, 200, &view);
            Ok(())
        }
        Err((status, code, message)) => fail(stream, status, &code, message),
    }
}

/// `GET /v1/computer/sessions/{agent}/live`: SSE with an initial state, then
/// state changes and live frames while this subscriber is connected.
pub(super) fn live(
    state: &Arc<ChannelState>,
    agent: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if validate_bot_id(agent).is_err() {
        return fail(stream, 400, "invalid_agent_id", "not an assistant id");
    }
    let (sender, receiver) = mpsc::sync_channel::<Json>(8);
    let (initial, subscription) = match state.computer.subscribe_live(agent, sender) {
        Ok(found) => found,
        Err((status, code, message)) => return fail(stream, status, &code, message),
    };
    if let Err(error) = sse::write_headers(stream) {
        return Err(error.to_string());
    }
    if sse::state(stream, &initial).is_err() {
        return Ok(());
    }
    pump(state, stream, &receiver);
    drop(subscription);
    Ok(())
}

fn event_name(value: &Json) -> &'static str {
    match value.get("type").and_then(Json::as_str) {
        Some("frame") => "frame",
        Some("status") => "status",
        Some("url") => "url",
        Some("tabs") => "tabs",
        Some("state") => "state",
        Some("error") => "error",
        _ => "message",
    }
}

fn pump(state: &Arc<ChannelState>, stream: &mut TcpStream, receiver: &mpsc::Receiver<Json>) {
    while !state.stop.load(Ordering::SeqCst) {
        match receiver.recv_timeout(KEEP_ALIVE) {
            Ok(value) => {
                let name = event_name(&value);
                let closed = name == "error"
                    || (name == "state"
                        && value.get("state").and_then(Json::as_str) == Some("closed"));
                if sse::event(stream, name, &value).is_err() || closed {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if sse::keep_alive(stream).is_err() {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}
