use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::provider::{SystemCredentials, SystemHttp};
use crate::setup::{self, catalog};
use crate::subscription::config::Deps;

use super::problem::Problem;
use super::routes::{self, respond, respond_problem};
use super::{ChannelState, http, status};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "setup" {
        return None;
    }
    if parts.len() == 2 {
        return Some(match request.method.as_str() {
            "GET" => get_state(state, stream),
            _ => not_allowed(stream),
        });
    }
    if parts.len() == 3 && parts[2] == "options" {
        return Some(options_route(request, stream));
    }
    if parts.len() == 4 && parts[2] == "provider" && parts[3] == "key" {
        return Some(match request.method.as_str() {
            "POST" => connect_key(state, request, stream),
            "DELETE" => super::setup_keys::disconnect(state, request, stream),
            _ => not_allowed(stream),
        });
    }
    if parts.len() == 4 && parts[2] == "provider" && parts[3] == "check" {
        return Some(match request.method.as_str() {
            "POST" => super::setup_keys::check(state, request, stream),
            _ => not_allowed(stream),
        });
    }
    if parts.len() == 4 && parts[2] == "provider" && parts[3] == "local" {
        return Some(match request.method.as_str() {
            "POST" => connect_local(state, request, stream),
            _ => not_allowed(stream),
        });
    }
    if parts.len() == 3 && parts[2] == "workspace" {
        return Some(match request.method.as_str() {
            "POST" => set_workspace(state, request, stream),
            _ => not_allowed(stream),
        });
    }
    if parts.len() == 3 && parts[2] == "bot" {
        return Some(match request.method.as_str() {
            "POST" => create_bot(state, request, stream),
            _ => not_allowed(stream),
        });
    }
    if parts.len() >= 3 && parts[2] == "subscriptions" {
        return Some(super::subscription::route(
            state,
            request,
            stream,
            &parts[3..],
        ));
    }
    Some(not_found(stream))
}

fn options_route(request: &http::Request, stream: &mut TcpStream) -> Result<(), String> {
    match request.method.as_str() {
        "GET" => {
            respond(stream, 200, &setup::options::setup_options());
            Ok(())
        }
        _ => not_allowed(stream),
    }
}

fn get_state(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let view = match setup::state::setup_state(&state.app_data) {
        Ok(view) => view,
        Err(error) => return fail(stream, error),
    };
    let engine = {
        let supervisor = routes::supervisor(state)?;
        status::to_json(&supervisor.status())
    };
    let view = match view {
        Json::Object(mut entries) => {
            entries.push(("engine".to_string(), engine));
            Json::Object(entries)
        }
        other => other,
    };
    respond(stream, 200, &view);
    Ok(())
}

type KeyFields<'a> = (
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
);

fn connect_key_fields(body: &Json) -> Result<KeyFields<'_>, setup::SetupError> {
    setup::allow_fields(body, &["provider", "key", "model", "account_id", "label"])?;
    Ok((
        setup::required_text(body, "provider")?,
        setup::required_text(body, "key")?,
        setup::text(body, "model")?,
        setup::text(body, "account_id")?,
        setup::text(body, "label")?,
    ))
}

fn connect_key(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(problem) => return reject(stream, 400, problem),
    };
    let (provider, key, model, account_id, label) = match connect_key_fields(&body) {
        Ok(fields) => fields,
        Err(error) => return fail(stream, error),
    };
    let profile = match catalog::hosted(provider) {
        Ok(profile) => profile,
        Err(error) => return fail(stream, error),
    };
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => {
            return fail(
                stream,
                setup::SetupError::unavailable("store_error", message),
            );
        }
    };
    let deps = Deps::system_for(&state.app_data);
    match setup::provider::connect_setup_provider_account(
        &state.app_data,
        &deps,
        profile,
        key,
        model,
        store,
        account_id,
        label,
    ) {
        Ok(outcome) => {
            respond(stream, 200, &outcome.to_json());
            Ok(())
        }
        Err(error) => fail(stream, error),
    }
}

fn connect_local(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(problem) => return reject(stream, 400, problem),
    };
    if let Err(error) = setup::allow_fields(&body, &["provider", "api_base", "model"]) {
        return fail(stream, error);
    }
    let provider = match setup::required_text(&body, "provider") {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    let api_base = match setup::text(&body, "api_base") {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    let model = match setup::text(&body, "model") {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    let profile = match catalog::local(provider) {
        Ok(profile) => profile,
        Err(error) => return fail(stream, error),
    };
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => {
            return fail(
                stream,
                setup::SetupError::unavailable("store_error", message),
            );
        }
    };
    match setup::provider::connect_local(
        &state.app_data,
        store,
        profile,
        api_base,
        model,
        Arc::new(SystemHttp),
        Arc::new(SystemCredentials::for_app_data(&state.app_data)),
    ) {
        Ok(outcome) => {
            respond(stream, 200, &outcome.to_json());
            Ok(())
        }
        Err(error) => fail(stream, error),
    }
}

fn set_workspace(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(problem) => return reject(stream, 400, problem),
    };
    if let Err(error) = setup::allow_fields(&body, &["path"]) {
        return fail(stream, error);
    }
    let path = match setup::required_text(&body, "path") {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    match setup::workspace::set_workspace(&state.app_data, path) {
        Ok(outcome) => {
            routes::supervisor(state)?.reload_policy();
            respond(stream, 200, &outcome.to_json());
            Ok(())
        }
        Err(error) => fail(stream, error),
    }
}

fn create_bot(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(problem) => return reject(stream, 400, problem),
    };
    if let Err(error) = setup::allow_fields(&body, &["name"]) {
        return fail(stream, error);
    }
    let name = match setup::text(&body, "name") {
        Ok(value) => value,
        Err(error) => return fail(stream, error),
    };
    match setup::bot::create_main_bot(&state.app_data, name) {
        Ok((view, created)) => {
            respond(stream, if created { 201 } else { 200 }, &view);
            Ok(())
        }
        Err(error) => fail(stream, error),
    }
}

pub(super) fn parse_body(request: &http::Request) -> Result<Json, Problem> {
    request
        .json()
        .map_err(|error| Problem::new("invalid_json", error.to_string()))
}

pub(super) fn fail(stream: &mut TcpStream, error: setup::SetupError) -> Result<(), String> {
    respond_problem(
        stream,
        error.status,
        Problem::new(error.code, error.message),
    );
    Ok(())
}

fn reject(stream: &mut TcpStream, status_code: u16, problem: Problem) -> Result<(), String> {
    respond_problem(stream, status_code, problem);
    Ok(())
}

pub(super) fn not_allowed(stream: &mut TcpStream) -> Result<(), String> {
    respond_problem(
        stream,
        405,
        Problem::new("method_not_allowed", "method not allowed"),
    );
    Ok(())
}

pub(super) fn not_found(stream: &mut TcpStream) -> Result<(), String> {
    respond_problem(stream, 404, Problem::new("not_found", "not found"));
    Ok(())
}
