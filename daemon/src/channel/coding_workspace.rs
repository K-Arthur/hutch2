//! C1 coding workspace routes: engines, workspaces and sessions.
//!
//! `/v1/coding/runs*` stays with the legacy coding lane module; everything
//! else under `/v1/coding` is routed here. Every mutating route accepts an
//! Idempotency-Key and replays the first answer when the same key is retried.

mod engines;
mod sessions;
mod workspaces;

use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use crate::coding::CodingError;
use crate::json::Json;

use super::problem::Problem;
use super::{ChannelState, http, routes};

/// Route-scoped coding state: the service plus the small replay cache for
/// mutating routes keyed by Idempotency-Key.
pub(crate) struct CodingRoute {
    pub workspace: Arc<crate::coding::CodingWorkspace>,
    pub keys: Mutex<HashMap<String, Json>>,
}

impl CodingRoute {
    pub(crate) fn new(workspace: Arc<crate::coding::CodingWorkspace>) -> Self {
        Self {
            workspace,
            keys: Mutex::new(HashMap::new()),
        }
    }
}

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 3 || parts[0] != "v1" || parts[1] != "coding" {
        return None;
    }
    match parts[2] {
        "engines" => {
            let _ = engines::route(state, request, stream, parts);
            Some(Ok(()))
        }
        "workspaces" => {
            let _ = workspaces::route(state, request, stream, parts);
            Some(Ok(()))
        }
        "sessions" => {
            let _ = sessions::route(state, request, stream, parts);
            Some(Ok(()))
        }
        _ => None,
    }
}

pub(super) fn json_body(request: &http::Request, stream: &mut TcpStream) -> Result<Json, ()> {
    match request.json() {
        Ok(value) => Ok(value),
        Err(error) => {
            fail_problem(stream, 400, "invalid_json", &error.to_string());
            Err(())
        }
    }
}

pub(super) fn required_text(body: &Json, key: &str, stream: &mut TcpStream) -> Result<String, ()> {
    body.get(key)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            fail_problem(
                stream,
                400,
                "invalid_request",
                &format!("{key} is required"),
            );
        })
}

pub(super) fn optional_text(body: &Json, key: &str) -> Result<Option<String>, Problem> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(value)) => {
            let trimmed = value.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        Some(_) => Err(Problem::new(
            "invalid_request",
            format!("{key} must be a string"),
        )),
    }
}

pub(super) fn reject_unknown(body: &Json, allowed: &[&str]) -> Result<(), Problem> {
    let Some(entries) = body.as_object() else {
        return Err(Problem::new(
            "invalid_request",
            "the body must be an object",
        ));
    };
    for (key, _) in entries {
        if !allowed.contains(&key.as_str()) {
            return Err(Problem::new(
                "invalid_request",
                format!("unknown field {key}"),
            ));
        }
    }
    Ok(())
}

pub(super) fn cached_response(
    state: &Arc<ChannelState>,
    request: &http::Request,
    scope: &str,
) -> Option<Json> {
    let key = idempotency_key(request)?;
    let map_key = format!("{scope}:{key}");
    super::lock(&state.coding.keys).get(&map_key).cloned()
}

pub(super) fn remember_response(
    state: &Arc<ChannelState>,
    request: &http::Request,
    scope: &str,
    value: &Json,
) {
    let Some(key) = idempotency_key(request) else {
        return;
    };
    let map_key = format!("{scope}:{key}");
    let mut keys = super::lock(&state.coding.keys);
    if keys.len() >= 512 {
        keys.clear();
    }
    keys.insert(map_key, value.clone());
}

fn idempotency_key(request: &http::Request) -> Option<String> {
    let key = request.header("idempotency-key")?.trim().to_string();
    (key.len() >= 8).then_some(key)
}

pub(super) fn respond(stream: &mut TcpStream, status: u16, value: &Json) {
    routes::respond(stream, status, value);
}

pub(super) fn fail_problem(stream: &mut TcpStream, status: u16, code: &'static str, message: &str) {
    routes::respond_problem(stream, status, Problem::new(code, message));
}

pub(super) fn fail_coding(stream: &mut TcpStream, error: CodingError) {
    let problem = Problem::new(error.code, error.message).retryable(error.status >= 500);
    routes::respond_problem(stream, error.status, problem);
}

pub(super) fn method_not_allowed(stream: &mut TcpStream) {
    fail_problem(
        stream,
        405,
        "method_not_allowed",
        "method not allowed for this route",
    );
}

pub(super) fn not_found(stream: &mut TcpStream, path: &str) {
    fail_problem(stream, 404, "not_found", &format!("no route for {path}"));
}
