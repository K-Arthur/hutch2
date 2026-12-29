//! Drafts, approval-gated send requests, mailbox actions and live mail events.

use std::io::Write;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::json::Json;

use super::super::ChannelState;
use super::super::http;
use super::super::sse;
use super::{idempotency_key, parse_body, parse_id, remember, replay, respond_result};

fn drafts_list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let _ = crate::mail::send::reconcile(&state.mail);
    respond_result(stream, 200, crate::mail::drafts::list(&state.mail))
}

fn draft_create(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let key = idempotency_key(request);
    if let Some(done) = replay(state, key.as_deref(), stream) {
        return done;
    }
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let result = crate::mail::drafts::create(&state.mail, &body);
    if let Ok(ref value) = result {
        remember(state, key.as_deref(), value);
    }
    respond_result(stream, 201, result)
}

fn draft_get(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    let id = match parse_id(id, "draft_not_found", "draft") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    let _ = crate::mail::send::reconcile(&state.mail);
    respond_result(stream, 200, crate::mail::drafts::get(&state.mail, id))
}

fn draft_patch(
    state: &Arc<ChannelState>,
    id: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let key = idempotency_key(request);
    if let Some(done) = replay(state, key.as_deref(), stream) {
        return done;
    }
    let id = match parse_id(id, "draft_not_found", "draft") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let result = crate::mail::drafts::patch(&state.mail, id, &body);
    if let Ok(ref value) = result {
        remember(state, key.as_deref(), value);
    }
    respond_result(stream, 200, result)
}

fn draft_request_send(
    state: &Arc<ChannelState>,
    id: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let id = match parse_id(id, "draft_not_found", "draft") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    let key = idempotency_key(request);
    let result = crate::mail::send::request_send(&state.mail, id, key.as_deref());
    respond_result(stream, 200, result)
}

fn action_apply(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let key = idempotency_key(request);
    if let Some(done) = replay(state, key.as_deref(), stream) {
        return done;
    }
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let result = crate::mail::actions::apply(&state.mail, &body);
    if let Ok(ref value) = result {
        remember(state, key.as_deref(), value);
    }
    respond_result(stream, 201, result)
}

fn action_undo(
    state: &Arc<ChannelState>,
    id: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let key = idempotency_key(request);
    if let Some(done) = replay(state, key.as_deref(), stream) {
        return done;
    }
    let id = match parse_id(id, "action_not_found", "action") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    let result = crate::mail::actions::undo(&state.mail, id);
    if let Ok(ref value) = result {
        remember(state, key.as_deref(), value);
    }
    respond_result(stream, 200, result)
}

/// `GET /v1/mail/events?after=` streams live account/action/send state.
pub(super) fn events(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let after = match request.query_u32("after", 0) {
        Ok(after) => u64::from(after),
        Err(message) => {
            return super::reject(stream, 400, "bad_query", message);
        }
    };
    if let Err(error) = sse::write_headers(stream) {
        return Err(error.to_string());
    }
    let mut last = after;
    while !state.stop.load(Ordering::SeqCst) {
        let events = if last == after {
            state.mail.events.since(last, 100)
        } else {
            state.mail.events.wait(last, Duration::from_secs(15))
        };
        if events.is_empty() {
            if sse::keep_alive(stream).is_err() {
                break;
            }
            continue;
        }
        for (seq, event) in events {
            let kind = event
                .get("type")
                .and_then(Json::as_str)
                .unwrap_or("message");
            let frame = format!("id: {seq}\nevent: {kind}\ndata: {event}\n\n");
            if stream
                .write_all(frame.as_bytes())
                .and_then(|_| stream.flush())
                .is_err()
            {
                return Ok(());
            }
            last = seq;
        }
    }
    Ok(())
}

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    Some(match (request.method.as_str(), rest) {
        ("GET", ["events"]) => events(state, request, stream),
        ("GET", ["drafts"]) => drafts_list(state, stream),
        ("POST", ["drafts"]) => draft_create(state, request, stream),
        ("GET", ["drafts", id]) => draft_get(state, id, stream),
        ("PATCH", ["drafts", id]) => draft_patch(state, id, request, stream),
        ("POST", ["drafts", id, "request-send"]) => draft_request_send(state, id, request, stream),
        ("POST", ["actions"]) => action_apply(state, request, stream),
        ("POST", ["actions", id, "undo"]) => action_undo(state, id, request, stream),
        _ => return None,
    })
}
