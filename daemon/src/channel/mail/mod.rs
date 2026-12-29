//! `/v1/mail/*` bearer-gated routes. Every call stays on loopback, returns
//! JSON with the existing problem shape and never includes secret values.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::mail::types::{MailError, MailResult};

use super::ChannelState;
use super::problem::Problem;
use super::{http, routes};

mod accounts;
mod content;
mod drafts;
mod imap;

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "mail" {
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
    if let Some(result) = accounts::route(state, request, stream, rest) {
        return result;
    }
    if let Some(result) = content::route(state, request, stream, rest) {
        return result;
    }
    if let Some(result) = drafts::route(state, request, stream, rest) {
        return result;
    }
    not_found(stream, &request.path)
}

pub(super) fn respond(stream: &mut TcpStream, status: u16, value: &Json) {
    routes::respond(stream, status, value);
}

pub(super) fn respond_result(
    stream: &mut TcpStream,
    status: u16,
    result: MailResult<Json>,
) -> Result<(), String> {
    match result {
        Ok(value) => {
            respond(stream, status, &value);
            Ok(())
        }
        Err(error) => {
            respond_problem(stream, error);
            Ok(())
        }
    }
}

pub(super) fn respond_problem(stream: &mut TcpStream, error: MailError) {
    routes::respond_problem(stream, error.status, error.to_problem());
}

pub(super) fn reject(
    stream: &mut TcpStream,
    status: u16,
    code: &str,
    message: impl Into<String>,
) -> Result<(), String> {
    routes::respond_problem(stream, status, Problem::new(code, message));
    Ok(())
}

pub(super) fn not_found(stream: &mut TcpStream, path: &str) -> Result<(), String> {
    reject(
        stream,
        404,
        "not_found",
        format!("no mail route for {path}"),
    )
}

pub(super) fn parse_body(request: &http::Request, allow_empty: bool) -> MailResult<Json> {
    if request.body.is_empty() {
        return if allow_empty {
            Ok(Json::object(vec![]))
        } else {
            Err(MailError::bad_request("request body is required"))
        };
    }
    let value = request
        .json()
        .map_err(|error| MailError::bad_request(error.to_string()))?;
    if value.as_object().is_none() {
        return Err(MailError::bad_request("request body must be a JSON object"));
    }
    Ok(value)
}

pub(super) fn idempotency_key(request: &http::Request) -> Option<String> {
    request
        .header("idempotency-key")
        .filter(|key| key.len() >= 8)
        .map(str::to_string)
}

pub(super) fn replay(
    state: &Arc<ChannelState>,
    key: Option<&str>,
    stream: &mut TcpStream,
) -> Option<Result<(), String>> {
    let cached = state.mail.replay_idempotent(key)?;
    Some(respond_result(stream, 200, Ok(cached)))
}

pub(super) fn remember(state: &Arc<ChannelState>, key: Option<&str>, response: &Json) {
    state.mail.remember_idempotent(key, response);
}

pub(super) fn parse_id<'a>(value: &'a str, code: &str, what: &str) -> MailResult<&'a str> {
    if value.is_empty()
        || value.len() > 200
        || value.contains('/')
        || value.chars().any(char::is_control)
    {
        return Err(MailError::not_found(
            code,
            format!("{what} {value} is not valid"),
        ));
    }
    Ok(value)
}
