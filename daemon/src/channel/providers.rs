//! Provider catalog, account-profile and runtime routes. Read-only views never
//! return secret values; mutations go through the account/runtime stores.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::provider::catalog::{self, CatalogQuery};
use crate::provider::runtime::{self, RuntimeId};

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn provider_catalog_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.first() != Some(&"v1") || parts.get(1) != Some(&"providers") {
        return None;
    }
    if parts.get(2) == Some(&"keys") {
        return None;
    }
    match (request.method.as_str(), parts.len()) {
        ("GET", 2) => Some(list_providers(state, request, stream)),
        ("GET", 3) => Some(provider_detail(state, parts[2], stream)),
        ("GET", 4) if parts[3] == "models" => Some(provider_models(state, parts[2], stream)),
        ("GET", 4) if parts[3] == "accounts" => Some(list_accounts(state, parts[2], stream)),
        ("POST", 5) if parts[3] == "accounts" && parts[4] == "select" => {
            Some(select_account(state, parts[2], request, stream))
        }
        ("DELETE", 5) if parts[3] == "accounts" => {
            Some(delete_account(state, parts[2], parts[4], stream))
        }
        (_, 2..=5) => Some(not_allowed(stream, "unsupported provider catalog request")),
        _ => None,
    }
}

pub(super) fn runtime_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.first() != Some(&"v1") || parts.get(1) != Some(&"runtimes") {
        return None;
    }
    match (request.method.as_str(), parts.len()) {
        ("GET", 2) => Some(list_runtimes(state, stream)),
        ("POST", 3) if parts[2] == "selection" => Some(select_runtime(state, request, stream)),
        (_, 2..=3) => Some(not_allowed(stream, "unsupported runtimes request")),
        _ => None,
    }
}

fn list_providers(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let query = match CatalogQuery::parse_filtered(
        request.query_value("category"),
        request.query_value("capability"),
        request.query_value("group"),
    ) {
        Ok(query) => query,
        Err(error) => return invalid(stream, error),
    };
    match catalog::list(&state.app_data, &query) {
        Ok(view) => {
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => unavailable(stream, &error),
    }
}

fn provider_detail(
    state: &Arc<ChannelState>,
    provider_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    match catalog::detail(&state.app_data, provider_id) {
        Ok(view) => {
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) if error.starts_with("unknown provider") => {
            routes::respond_problem(stream, 404, Problem::new("provider_not_found", error));
            Ok(())
        }
        Err(error) => unavailable(stream, &error),
    }
}

fn provider_models(
    state: &Arc<ChannelState>,
    provider_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    match catalog::models(&state.app_data, provider_id) {
        Ok(view) => {
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) if error.starts_with("unknown provider") => {
            routes::respond_problem(stream, 404, Problem::new("provider_not_found", error));
            Ok(())
        }
        Err(error) => unavailable(stream, &error),
    }
}

fn list_accounts(
    state: &Arc<ChannelState>,
    provider_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let records = match crate::provider::load_providers(&state.app_data) {
        Ok(records) => records,
        Err(error) => return unavailable(stream, &error),
    };
    let known = crate::provider::definition::find(provider_id).is_some()
        || records.contains_key(provider_id);
    if !known {
        routes::respond_problem(
            stream,
            404,
            Problem::new(
                "provider_not_found",
                format!("unknown provider {provider_id}"),
            ),
        );
        return Ok(());
    }
    let providers: Vec<_> = records
        .values()
        .map(|record| record.provider.clone())
        .collect();
    match crate::provider::auth::load_or_migrate(&state.app_data, &providers) {
        Ok(stored) => {
            routes::respond(
                stream,
                200,
                &crate::provider::auth::accounts_view(&stored, provider_id),
            );
            Ok(())
        }
        Err(error) => unavailable(stream, &error),
    }
}

fn select_account(
    state: &Arc<ChannelState>,
    provider_id: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match body_object(request) {
        Ok(body) => body,
        Err(problem) => return reject(stream, 400, problem),
    };
    if let Err(problem) = allow_only(&body, &["account_id"]) {
        return reject(stream, 400, problem);
    }
    let Some(account_id) = body.get("account_id").and_then(Json::as_str) else {
        return reject(
            stream,
            400,
            Problem::new("invalid_field", "account_id is required"),
        );
    };
    match crate::provider::auth::select_account(&state.app_data, provider_id, account_id) {
        Ok(stored) => {
            routes::respond(
                stream,
                200,
                &crate::provider::auth::accounts_view(&stored, provider_id),
            );
            Ok(())
        }
        Err(error) => reject(stream, 404, Problem::new("account_not_found", error)),
    }
}

fn delete_account(
    state: &Arc<ChannelState>,
    provider_id: &str,
    account_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let credentials = crate::provider::SystemCredentials::for_app_data(&state.app_data);
    match crate::provider::auth::remove_account(
        &state.app_data,
        provider_id,
        account_id,
        &credentials,
    ) {
        Ok(removed) => {
            let view = Json::object(vec![
                ("removed", Json::Bool(true)),
                ("provider", Json::string(provider_id)),
                (
                    "account",
                    crate::provider::auth::account_view(&removed.profile),
                ),
                ("credential_removed", Json::Bool(removed.credential_removed)),
                ("credential_shared", Json::Bool(removed.credential_shared)),
                ("external_reference", Json::Bool(removed.external_reference)),
            ]);
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) if error.contains("has no account") => {
            reject(stream, 404, Problem::new("account_not_found", error))
        }
        Err(error) => unavailable(stream, &error),
    }
}

fn list_runtimes(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let preferences = match runtime::load(&state.app_data) {
        Ok(preferences) => preferences,
        Err(error) => return unavailable(stream, &error),
    };
    let view = Json::object(vec![
        ("runtimes", runtime::all_json()),
        ("selection", runtime::preferences_json(&preferences)),
    ]);
    routes::respond(stream, 200, &view);
    Ok(())
}

fn select_runtime(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match body_object(request) {
        Ok(body) => body,
        Err(problem) => return reject(stream, 400, problem),
    };
    if let Err(problem) = allow_only(&body, &["runtime", "bot_id"]) {
        return reject(stream, 400, problem);
    }
    let Some(name) = body.get("runtime").and_then(Json::as_str) else {
        return reject(
            stream,
            400,
            Problem::new("invalid_field", "runtime is required"),
        );
    };
    let Some(runtime_id) = RuntimeId::parse(name) else {
        return reject(
            stream,
            400,
            Problem::new("invalid_runtime", format!("unknown runtime {name}")),
        );
    };
    let bot_id = match body.get("bot_id") {
        None | Some(Json::Null) => None,
        Some(Json::String(value)) => Some(value.as_str()),
        Some(_) => {
            return reject(
                stream,
                400,
                Problem::new("invalid_field", "bot_id must be a string"),
            );
        }
    };
    match runtime::select(&state.app_data, bot_id, runtime_id) {
        Ok(preferences) => {
            routes::respond(stream, 200, &runtime::preferences_json(&preferences));
            Ok(())
        }
        Err(error) => reject(stream, 400, Problem::new("runtime_unavailable", error)),
    }
}

fn body_object(request: &http::Request) -> Result<Json, Problem> {
    if request.body.is_empty() {
        return Ok(Json::object(Vec::new()));
    }
    let value = request
        .json()
        .map_err(|error| Problem::new("invalid_json", error.to_string()))?;
    if value.as_object().is_none() {
        return Err(Problem::new("invalid_field", "body must be an object"));
    }
    Ok(value)
}

fn allow_only(body: &Json, fields: &[&str]) -> Result<(), Problem> {
    if let Some(entries) = body.as_object() {
        for (key, _) in entries {
            if !fields.contains(&key.as_str()) {
                return Err(Problem::new(
                    "invalid_field",
                    format!("unknown field {key}"),
                ));
            }
        }
    }
    Ok(())
}

fn not_allowed(stream: &mut TcpStream, message: &str) -> Result<(), String> {
    routes::respond_problem(stream, 405, Problem::new("method_not_allowed", message));
    Ok(())
}

fn invalid(stream: &mut TcpStream, message: String) -> Result<(), String> {
    routes::respond_problem(stream, 400, Problem::new("invalid_request", message));
    Ok(())
}

fn unavailable(stream: &mut TcpStream, message: &str) -> Result<(), String> {
    routes::respond_problem(
        stream,
        502,
        Problem::new("provider_catalog_unavailable", message),
    );
    Ok(())
}

fn reject(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    routes::respond_problem(stream, status, problem);
    Ok(())
}

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    provider_catalog_route(state, request, stream, parts)
        .or_else(|| runtime_route(state, request, stream, parts))
}
