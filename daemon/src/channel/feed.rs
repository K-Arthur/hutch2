//! `/v1/feed/instructions`: read, save and restore the Feed instructions.
//!
//! Saving is state-idempotent (identical text adds no version), so these
//! writes take no Idempotency-Key, the same as the setup mutations.

use std::net::TcpStream;
use std::sync::Arc;

use super::ChannelState;
use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};
use super::setup::{not_allowed, not_found, parse_body};
use crate::feed::{self, FeedError, Snapshot};
use crate::json::Json;

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 3 || parts[0] != "v1" || parts[1] != "feed" || parts[2] != "instructions" {
        return None;
    }
    Some(
        match (parts.len(), parts.get(3).copied(), request.method.as_str()) {
            (3, None, "GET") => read(state, stream),
            (3, None, "PUT") => write(state, request, stream),
            (4, Some("restore"), "POST") => restore(state, request, stream),
            (3, None, _) | (4, Some("restore"), _) => not_allowed(stream),
            _ => not_found(stream),
        },
    )
}

fn read(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    finish(stream, feed::load(&state.app_data).map(|s| (s, None)))
}

fn write(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let (content, label) = match parse_save(request) {
        Ok(parsed) => parsed,
        Err(problem) => return bad_request(stream, problem),
    };
    let saved = feed::save(&state.app_data, &content, label.as_deref());
    finish(
        stream,
        saved.map(|(snapshot, changed)| (snapshot, Some(changed))),
    )
}

fn restore(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let id = match parse_restore(request) {
        Ok(id) => id,
        Err(problem) => return bad_request(stream, problem),
    };
    let restored = feed::restore(&state.app_data, &id);
    finish(
        stream,
        restored.map(|(snapshot, changed)| (snapshot, Some(changed))),
    )
}

fn finish(
    stream: &mut TcpStream,
    outcome: Result<(Snapshot, Option<bool>), FeedError>,
) -> Result<(), String> {
    match outcome {
        Ok((snapshot, changed)) => respond(stream, 200, &snapshot.to_json(changed)),
        Err(error) => respond_problem(
            stream,
            error.status(),
            Problem::new(error.code(), error.message()),
        ),
    }
    Ok(())
}

fn bad_request(stream: &mut TcpStream, problem: Problem) -> Result<(), String> {
    respond_problem(stream, 400, problem);
    Ok(())
}

fn invalid(message: &str) -> Problem {
    Problem::new("invalid_instructions", message)
}

fn only_fields(body: &Json, allowed: &[&str]) -> Result<(), Problem> {
    let Some(entries) = body.as_object() else {
        return Err(invalid("the body must be a JSON object"));
    };
    match entries
        .iter()
        .find(|(key, _)| !allowed.contains(&key.as_str()))
    {
        Some((key, _)) => Err(Problem::new(
            "unknown_field",
            format!("unknown field {key:?}"),
        )),
        None => Ok(()),
    }
}

fn parse_save(request: &Request) -> Result<(String, Option<String>), Problem> {
    let body = parse_body(request)?;
    only_fields(&body, &["content", "label"])?;
    let content = body
        .get("content")
        .and_then(Json::as_str)
        .ok_or_else(|| invalid("`content` must be a string"))?;
    let label = match body.get("label") {
        None | Some(Json::Null) => None,
        Some(Json::String(label)) => Some(label.clone()),
        Some(_) => return Err(invalid("`label` must be a string")),
    };
    Ok((content.to_string(), label))
}

fn parse_restore(request: &Request) -> Result<String, Problem> {
    let body = parse_body(request)?;
    only_fields(&body, &["version_id"])?;
    body.get("version_id")
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| invalid("`version_id` must be a string"))
}
