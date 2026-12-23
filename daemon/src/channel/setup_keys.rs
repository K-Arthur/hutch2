use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::setup::{self, SetupError};
use crate::subscription::config::Deps;

use super::routes::{self, respond_problem};
use super::setup::{fail, parse_body};
use super::{ChannelState, http};

pub(super) fn check(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(problem) => return reject(stream, 400, problem),
    };
    if let Err(error) = setup::allow_fields(&body, &["provider", "model", "test"]) {
        return fail(stream, error);
    }
    let provider = match setup::required_text(&body, "provider") {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    let model = match setup::text(&body, "model") {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    let run_test = match test_flag(&body) {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => {
            return fail(stream, SetupError::unavailable("store_error", message));
        }
    };
    let deps = Deps::system_for(&state.app_data);
    match setup::provider::check_provider(&state.app_data, store, provider, model, run_test, &deps)
    {
        Ok(view) => {
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => fail(stream, error),
    }
}

pub(super) fn disconnect(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = if request.body.is_empty() {
        Json::object(Vec::new())
    } else {
        match parse_body(request) {
            Ok(body) => body,
            Err(problem) => return reject(stream, 400, problem),
        }
    };
    if let Err(error) = setup::allow_fields(&body, &["provider"]) {
        return fail(stream, error);
    }
    let provider = match provider_name(&body, request) {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    let deps = Deps::system_for(&state.app_data);
    match setup::provider::disconnect_provider(&state.app_data, provider, &deps) {
        Ok(view) => {
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => fail(stream, error),
    }
}

fn provider_name<'a>(body: &'a Json, request: &'a http::Request) -> Result<&'a str, SetupError> {
    if let Some(value) = setup::text(body, "provider")?
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(value);
    }
    request
        .query_value("provider")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| SetupError::invalid("invalid_field", "provider is required"))
}

fn test_flag(body: &Json) -> Result<bool, SetupError> {
    match body.get("test") {
        None | Some(Json::Null) => Ok(false),
        Some(Json::Bool(value)) => Ok(*value),
        Some(_) => Err(SetupError::invalid(
            "invalid_field",
            "test must be true or false",
        )),
    }
}

fn reject(
    stream: &mut TcpStream,
    status: u16,
    problem: super::problem::Problem,
) -> Result<(), String> {
    respond_problem(stream, status, problem);
    Ok(())
}
