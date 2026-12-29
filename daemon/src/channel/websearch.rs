//! `/v1/websearch/*` bearer-gated routes: provider selection, credential
//! references and per-provider capability state. Secrets are stored through
//! the allowlisted credential store and never returned.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::provider::{CredentialStore, SystemCredentials};
use crate::websearch::providers;

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "websearch" {
        return None;
    }
    let rest = &parts[2..];
    let method = request.method.as_str();
    match (method, rest) {
        ("GET", []) => Some(view(state, stream)),
        ("GET", ["providers"]) => Some(view(state, stream)),
        ("POST", ["config"]) | ("PUT", ["config"]) => Some(save(state, request, stream)),
        ("POST", ["providers", id, "key"]) => Some(store_key(state, request, stream, id)),
        ("DELETE", ["providers", id, "key"]) => Some(remove_key(state, stream, id)),
        (_, []) | (_, ["providers"]) | (_, ["config"]) => Some(method_not_allowed(
            stream,
            "/v1/websearch supports GET, POST/PUT config and provider key routes",
        )),
        _ => None,
    }
}

fn credentials(state: &ChannelState) -> SystemCredentials {
    SystemCredentials::for_app_data(&state.app_data)
}

fn view(state: &ChannelState, stream: &mut TcpStream) -> Result<(), String> {
    match providers::providers_view(&state.app_data, &credentials(state)) {
        Ok(value) => {
            routes::respond(stream, 200, &value);
            Ok(())
        }
        Err(error) => {
            routes::respond_problem(
                stream,
                502,
                Problem::new("websearch_config_unavailable", error),
            );
            Ok(())
        }
    }
}

fn save(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(value) if value.as_object().is_some() => value,
        Ok(_) => {
            routes::respond_problem(
                stream,
                400,
                Problem::new("invalid_json", "request body must be a JSON object"),
            );
            return Ok(());
        }
        Err(error) => {
            routes::respond_problem(stream, 400, Problem::new("invalid_json", error.to_string()));
            return Ok(());
        }
    };
    if let Err(error) = providers::save_config(&state.app_data, &body) {
        routes::respond_problem(stream, 400, Problem::new("invalid_websearch_config", error));
        return Ok(());
    }
    view(state, stream)
}

fn parse_key_body(body: &Json) -> Result<(String, Option<String>), Problem> {
    let entries = body.as_object().unwrap_or(&[]);
    if entries
        .iter()
        .any(|(key, _)| key != "key" && key != "credential_ref")
    {
        return Err(Problem::new(
            "invalid_field",
            "only key and credential_ref are accepted",
        ));
    }
    let secret = body
        .get("key")
        .and_then(Json::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| Problem::new("invalid_field", "key is required and must not be empty"))?;
    if secret.len() > 4096 || secret.chars().any(|ch| ch.is_control()) {
        return Err(Problem::new(
            "invalid_field",
            "key is malformed or too long",
        ));
    }
    let reference = body
        .get("credential_ref")
        .and_then(Json::as_str)
        .map(str::to_string);
    Ok((secret.trim().to_string(), reference))
}

fn store_key(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    raw_id: &str,
) -> Result<(), String> {
    let Some(definition) = providers::find(raw_id) else {
        routes::respond_problem(
            stream,
            404,
            Problem::new(
                "search_provider_not_found",
                format!("unknown search provider {raw_id}"),
            ),
        );
        return Ok(());
    };
    let body = match request.json() {
        Ok(value) if value.as_object().is_some() => value,
        _ => {
            routes::respond_problem(
                stream,
                400,
                Problem::new("invalid_json", "request body must be a JSON object"),
            );
            return Ok(());
        }
    };
    let (secret, requested_ref) = match parse_key_body(&body) {
        Ok(parsed) => parsed,
        Err(problem) => {
            routes::respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    let config = match providers::load_config(&state.app_data) {
        Ok(config) => config,
        Err(error) => {
            routes::respond_problem(
                stream,
                502,
                Problem::new("websearch_config_unavailable", error),
            );
            return Ok(());
        }
    };
    let reference =
        requested_ref.unwrap_or_else(|| providers::credential_ref_for(&config, definition));
    if let Err(error) = credentials(state).provider_key_store(&reference, &secret) {
        routes::respond_problem(stream, 400, Problem::new("credential_store_failed", error));
        return Ok(());
    }
    view(state, stream)
}

fn remove_key(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    raw_id: &str,
) -> Result<(), String> {
    let Some(definition) = providers::find(raw_id) else {
        routes::respond_problem(
            stream,
            404,
            Problem::new(
                "search_provider_not_found",
                format!("unknown search provider {raw_id}"),
            ),
        );
        return Ok(());
    };
    let config = match providers::load_config(&state.app_data) {
        Ok(config) => config,
        Err(error) => {
            routes::respond_problem(
                stream,
                502,
                Problem::new("websearch_config_unavailable", error),
            );
            return Ok(());
        }
    };
    let reference = providers::credential_ref_for(&config, definition);
    match credentials(state).provider_key_remove(&reference) {
        Ok(_) => view(state, stream),
        Err(error) => {
            routes::respond_problem(stream, 400, Problem::new("credential_store_failed", error));
            Ok(())
        }
    }
}

fn method_not_allowed(stream: &mut TcpStream, message: &str) -> Result<(), String> {
    routes::respond_problem(stream, 405, Problem::new("method_not_allowed", message));
    Ok(())
}
