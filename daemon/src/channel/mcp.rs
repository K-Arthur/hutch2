//! `/v1/mcp/*` routes: status, tool listing/calls through the lazy registry,
//! scrubbed logs, config reload and curated preset installation.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::mcp;

use super::http::Request;
use super::problem::Problem;
use super::{ChannelState, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 3 || parts[0] != "v1" || parts[1] != "mcp" {
        return None;
    }
    Some(match (request.method.as_str(), &parts[2..]) {
        ("GET", ["servers"]) => status(state, stream),
        ("GET", ["presets"]) => {
            routes::respond(stream, 200, &mcp::presets_json());
            Ok(())
        }
        ("POST", ["reload"]) => reload(state, stream),
        ("POST", ["presets", id]) => install_preset(state, id, request, stream),
        ("POST", ["presets", id, "install"]) => install_preset(state, id, request, stream),
        ("GET", ["servers", name]) => one_status(state, name, stream),
        ("GET", ["servers", name, "tools"]) => tools(state, name, request, stream),
        ("POST", ["servers", name, "call"]) => call(state, name, request, stream),
        ("GET", ["servers", name, "logs"]) => logs(state, name, stream),
        ("POST", ["servers", _name, "cancel"]) => {
            state.mcp.close_all();
            routes::respond(
                stream,
                200,
                &Json::object(vec![("cancelled", Json::from(true))]),
            );
            Ok(())
        }
        (_, _) => fail(
            stream,
            404,
            Problem::new("not_found", "no route for this MCP path"),
        ),
    })
}

fn status(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    match state.mcp.status() {
        Ok(view) => {
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => fail(stream, 502, Problem::new("mcp_status_failed", error)),
    }
}

fn one_status(state: &Arc<ChannelState>, name: &str, stream: &mut TcpStream) -> Result<(), String> {
    let all = match state.mcp.status() {
        Ok(Json::Array(items)) => items,
        Ok(other) => {
            routes::respond(stream, 200, &other);
            return Ok(());
        }
        Err(error) => return fail(stream, 502, Problem::new("mcp_status_failed", error)),
    };
    match all
        .into_iter()
        .find(|item| item.get("name").and_then(Json::as_str) == Some(name))
    {
        Some(view) => {
            routes::respond(stream, 200, &view);
            Ok(())
        }
        None => fail(
            stream,
            404,
            Problem::new("unknown_mcp_server", format!("unknown MCP server {name}")),
        ),
    }
}

fn reload(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    match state.mcp.reload() {
        Ok(()) => {
            let view = Json::object(vec![("reloaded", Json::from(true))]);
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => fail(stream, 502, Problem::new("mcp_reload_failed", error)),
    }
}

fn install_preset(
    state: &Arc<ChannelState>,
    id: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match optional_json(request) {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error)),
    };
    let options = mcp::InstallOptions {
        server_name: body
            .get("server")
            .and_then(Json::as_str)
            .map(str::to_string),
        force: body.get("force").and_then(Json::as_bool).unwrap_or(false),
        command_override: body
            .get("command")
            .and_then(Json::as_str)
            .map(str::to_string),
    };
    match mcp::install_preset(&state.app_data, id, &options) {
        Ok(view) => {
            routes::respond(stream, 201, &view);
            Ok(())
        }
        Err(error) if error.starts_with("unknown MCP preset") => {
            fail(stream, 404, Problem::new("unknown_preset", error))
        }
        Err(error) if error.contains("already exists") => {
            fail(stream, 409, Problem::new("mcp_server_exists", error))
        }
        Err(error) => fail(stream, 400, Problem::new("mcp_install_failed", error)),
    }
}

fn tools(
    state: &Arc<ChannelState>,
    name: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    let bot = request.query_value("bot");
    match mcp::offered_tools_via(&state.mcp, &store, name, bot) {
        Ok(offered) => {
            let views: Vec<Json> = offered.iter().map(|tool| tool.to_json()).collect();
            routes::respond(stream, 200, &Json::Array(views));
            Ok(())
        }
        Err(error) if error.contains("unknown MCP server") => {
            fail(stream, 404, Problem::new("unknown_mcp_server", error))
        }
        Err(error) => fail(stream, 502, Problem::new("mcp_tools_failed", error)),
    }
}

fn call(
    state: &Arc<ChannelState>,
    name: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error.to_string())),
    };
    let run_id = body.get("run_id").and_then(Json::as_str).unwrap_or("");
    let tool = body.get("tool").and_then(Json::as_str).unwrap_or("");
    if run_id.is_empty() || tool.is_empty() {
        return fail(
            stream,
            400,
            Problem::new("bad_request", "run_id and tool are required"),
        );
    }
    let arguments = body
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| Json::object(vec![]));
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    match mcp::call_tool_via(
        Arc::clone(&state.mcp),
        store,
        Arc::clone(&state.agent_gate),
        run_id,
        name,
        tool,
        arguments,
    ) {
        Ok(result) => {
            routes::respond(stream, 200, &result.to_json());
            Ok(())
        }
        Err(error) if error.contains("unknown MCP server") => {
            fail(stream, 404, Problem::new("unknown_mcp_server", error))
        }
        Err(error) => fail(stream, 502, Problem::new("mcp_call_failed", error)),
    }
}

fn logs(state: &Arc<ChannelState>, name: &str, stream: &mut TcpStream) -> Result<(), String> {
    match state.mcp.server_logs(name) {
        Ok(view) => {
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => fail(stream, 502, Problem::new("mcp_logs_failed", error)),
    }
}

fn optional_json(request: &Request) -> Result<Json, String> {
    if request.body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Json::object(vec![]));
    }
    request.json().map_err(|error| error.to_string())
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    routes::respond_problem(stream, status, problem);
    Ok(())
}
