//! `/v1/studio/*` bearer-gated routes: content plans, item lifecycle, variant
//! validation/derivation, hash-bound approvals, safe publishing, export
//! bundles, account token lifecycle, workflow presets and agent tools.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::studio::RouteError;
use crate::studio::accounts;

use super::problem::Problem;

mod connect;
mod plans;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "studio" {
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
    let method = request.method.as_str();
    match (method, rest) {
        ("GET", ["status"]) => respond(stream, 200, state.studio.status()),
        ("GET", ["platforms"]) => respond(stream, 200, state.studio.platform_list()),
        ("GET", ["tools"]) => respond(stream, 200, state.studio.list_tools()),
        ("GET", ["workflows"]) => respond(stream, 200, state.studio.list_workflows()),
        ("GET", ["overview"]) => {
            let _guard = state.studio.lock_ops();
            let result = state.studio.overview();
            drop(_guard);
            finish(stream, 200, result)
        }
        ("POST", ["tools", name]) => {
            let body = match parse_body(request, true) {
                Ok(body) => body,
                Err(error) => return report(stream, error),
            };
            finish(stream, 200, state.studio.call_tool(name, &body))
        }
        ("GET", ["accounts"]) => {
            let _guard = state.studio.lock_ops();
            let result = accounts::list_accounts(&state.studio).map(Json::Array);
            drop(_guard);
            finish(stream, 200, result)
        }
        ("POST", ["accounts"]) => accounts_post(state, request, stream),
        ("DELETE", ["accounts", id]) => accounts_delete(state, stream, id),
        ("POST", ["accounts", id, "refresh"]) => accounts_refresh(state, stream, id),
        ("POST", ["accounts", id, "disconnect"]) => {
            let _guard = state.studio.lock_ops();
            let result = accounts::disconnect_account(&state.studio, id);
            drop(_guard);
            finish(stream, 200, result)
        }
        ("POST", ["workflows", "run"]) => workflows_run(state, request, stream),
        ("POST", ["export"]) => export_bundle(state, request, stream),
        _ if rest.first() == Some(&"plans") => plans::route(state, request, stream, rest),
        _ if matches!(rest.first(), Some(&"staging" | &"settings" | &"oauth")) => {
            connect::route(state, request, stream, rest)
        }
        _ if rest.first() == Some(&"videogen") => {
            super::studio_videogen::route(state, request, stream, rest)
        }
        _ if matches!(rest.first(), Some(&"style-profiles" | &"edit-plans")) => {
            route_assistant_alias(state, request, stream, rest)
        }
        _ => fallback_problem(request, stream, rest),
    }
}

fn route_assistant_alias(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Result<(), String> {
    let handled = match rest.first().copied() {
        Some("style-profiles") => super::media_assistant::route_style(state, request, stream, rest),
        Some("edit-plans") => super::media_assistant::route_edit_plan(state, request, stream, rest),
        _ => None,
    };
    if let Some(res) = handled {
        return res;
    }
    problem(
        stream,
        404,
        "not_found",
        format!("no studio route for {}", request.path),
    )
}

fn fallback_problem(
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Result<(), String> {
    if known_path(rest) {
        problem(
            stream,
            405,
            "method_not_allowed",
            format!("method {} not allowed", request.method),
        )
    } else {
        problem(
            stream,
            404,
            "not_found",
            format!("no studio route for {}", request.path),
        )
    }
}

fn known_path(rest: &[&str]) -> bool {
    matches!(
        rest,
        ["accounts"]
            | ["accounts", _]
            | ["accounts", _, "refresh"]
            | ["accounts", _, "disconnect"]
            | ["workflows"]
            | ["workflows", "run"]
            | ["export"]
            | ["overview"]
            | ["status"]
            | ["platforms"]
            | ["tools"]
            | ["tools", _]
    )
}

fn accounts_post(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let _guard = state.studio.lock_ops();
    let result = accounts::upsert_account(&state.studio, &body);
    drop(_guard);
    if result.is_ok() {
        state.studio.notify_changed();
    }
    finish(stream, 200, result)
}

fn accounts_delete(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    let _guard = state.studio.lock_ops();
    let result = accounts::delete_account(&state.studio, id);
    drop(_guard);
    finish(stream, 200, result)
}

fn accounts_refresh(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    let _guard = state.studio.lock_ops();
    let epoch = accounts::now_epoch();
    let result = epoch.and_then(|epoch| accounts::refresh_account(&state.studio, id, epoch));
    drop(_guard);
    finish(stream, 200, result)
}

fn workflows_run(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, true) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let _guard = state.studio.lock_ops();
    let result = state.studio.run_workflow(&body);
    drop(_guard);
    finish(stream, 201, result)
}

fn export_bundle(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let plan = body.get("plan_id").and_then(Json::as_str).unwrap_or("");
    let item = body.get("item_id").and_then(Json::as_str).unwrap_or("");
    if plan.is_empty() || item.is_empty() {
        return report(
            stream,
            (
                400,
                "invalid_request".to_string(),
                "plan_id and item_id are required".to_string(),
            ),
        );
    }
    let _guard = state.studio.lock_ops();
    let result = state.studio.export_item(plan, item);
    drop(_guard);
    finish(stream, 200, result)
}

pub(super) fn parse_body(request: &http::Request, allow_empty: bool) -> Result<Json, RouteError> {
    if request.body.is_empty() {
        return if allow_empty {
            Ok(Json::object(vec![]))
        } else {
            Err((
                400,
                "invalid_json".to_string(),
                "request body is required".to_string(),
            ))
        };
    }
    let value = request
        .json()
        .map_err(|error| (400, "invalid_json".to_string(), error.to_string()))?;
    if value.as_object().is_none() {
        return Err((
            400,
            "invalid_json".to_string(),
            "request body must be a JSON object".to_string(),
        ));
    }
    Ok(value)
}

pub(super) fn finish(
    stream: &mut TcpStream,
    status: u16,
    result: Result<Json, RouteError>,
) -> Result<(), String> {
    match result {
        Ok(value) => respond(stream, status, value),
        Err(error) => report(stream, error),
    }
}

pub(super) fn respond(stream: &mut TcpStream, status: u16, value: Json) -> Result<(), String> {
    routes::respond(stream, status, &value);
    Ok(())
}

pub(super) fn report(stream: &mut TcpStream, error: RouteError) -> Result<(), String> {
    problem(stream, error.0, &error.1, error.2)
}

pub(super) fn problem(
    stream: &mut TcpStream,
    status: u16,
    code: &str,
    message: impl Into<String>,
) -> Result<(), String> {
    routes::respond_problem(stream, status, Problem::new(code, message));
    Ok(())
}
