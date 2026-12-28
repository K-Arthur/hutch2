//! `/v1/mcp/servers/*` management routes: preview, consent-checked install,
//! the real check, tool review, switching off, removal, per-server cancel and
//! OAuth sign-in (start, progress, cancel, sign out).
//! None of them reports a server as connected; only `verify` can make it
//! `ready`.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::mcp;
use crate::mcp::install::{self, Refused};

use super::http::Request;
use super::problem::Problem;
use super::{ChannelState, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    let app_data = &state.app_data;
    let mcp = &state.mcp;
    let outcome: Result<(u16, Json), Refused> = match (request.method.as_str(), &parts[2..]) {
        ("POST", ["servers", "inspect"]) => body(request)
            .and_then(|b| install::preview(app_data, b.get("config").unwrap_or(&Json::Null)))
            .map(|view| (200, view)),
        ("POST", ["servers"]) => body(request).and_then(|b| add(state, &b)),
        ("POST", ["servers", name, "consent"]) => body(request).and_then(|b| {
            let digest = b.get("consent_digest").and_then(Json::as_str).unwrap_or("");
            install::consent(app_data, name, digest).map(|view| (200, view))
        }),
        ("POST", ["servers", name, "verify"]) => mcp.verify(name).map(|v| (200, v)).map_err(check),
        ("POST", ["servers", name, "disable"]) => mcp
            .set_disabled(name, true)
            .map(|v| (200, v))
            .map_err(other),
        ("POST", ["servers", name, "enable"]) => mcp
            .set_disabled(name, false)
            .map(|v| (200, v))
            .map_err(other),
        ("POST", ["servers", name, "tools", tool, "review"]) => body(request).and_then(|b| {
            let decision = b.get("decision").and_then(Json::as_str).unwrap_or("");
            mcp.review_tool(name, tool, decision)
                .map(|v| (200, v))
                .map_err(other)
        }),
        ("POST", ["servers", name, "cancel"]) => mcp
            .close_server(name)
            .map(|()| (200, Json::object(vec![("cancelled", Json::from(true))])))
            .map_err(other),
        ("DELETE", ["servers", name]) => remove(state, request, name),
        ("PUT", ["servers", name, "grants"]) => body(request)
            .and_then(|b| install::set_grants(app_data, name, &b))
            .map(|v| (200, v)),
        ("POST", ["import"]) => body(request).and_then(|b| import(state, &b)),
        ("GET", ["servers", name, "preview"]) => {
            install::preview_saved(app_data, name).map(|v| (200, v))
        }
        _ => return oauth_route(state, request, stream, parts),
    };
    Some(answer(stream, outcome))
}

fn oauth_route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    let mcp = &state.mcp;
    let outcome: Result<(u16, Json), Refused> = match (request.method.as_str(), &parts[2..]) {
        ("POST", ["servers", name, "oauth", "start"]) => mcp::oauth::start(mcp, name)
            .map(|v| (200, v))
            .map_err(sign_in),
        ("GET", ["oauth", flow]) => mcp::oauth::status(flow)
            .map(|v| (200, v))
            .ok_or_else(|| refused(404, "unknown_flow", format!("no sign-in {flow}"))),
        ("POST", ["oauth", flow, "cancel"]) => match mcp::oauth::cancel(flow) {
            true => Ok((200, Json::object(vec![("cancelled", Json::from(true))]))),
            false => Err(refused(404, "unknown_flow", format!("no sign-in {flow}"))),
        },
        ("POST", ["servers", name, "disconnect"]) => mcp::oauth::disconnect(mcp, name)
            .map(|v| (200, v))
            .map_err(other),
        _ => return None,
    };
    Some(answer(stream, outcome))
}

fn answer(stream: &mut TcpStream, outcome: Result<(u16, Json), Refused>) -> Result<(), String> {
    match outcome {
        Ok((status, view)) => routes::respond(stream, status, &view),
        Err(refused) => {
            let mut problem = Problem::new(refused.code, refused.message);
            if let Some(preview) = refused.preview {
                problem = problem.with_details(Json::object(vec![("preview", preview)]));
            }
            routes::respond_problem(stream, refused.status, problem);
        }
    }
    Ok(())
}

fn body(request: &Request) -> Result<Json, Refused> {
    if request.body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Json::object(vec![]));
    }
    request
        .json()
        .map_err(|error| refused(400, "invalid_json", error.to_string()))
}

fn refused(status: u16, code: &'static str, message: String) -> Refused {
    Refused {
        status,
        code,
        message,
        preview: None,
    }
}

fn other(message: String) -> Refused {
    if message.starts_with("unknown MCP server") {
        refused(404, "unknown_mcp_server", message)
    } else {
        refused(400, "mcp_request_failed", message)
    }
}

fn sign_in(message: String) -> Refused {
    if message.starts_with("unknown MCP server") {
        refused(404, "unknown_mcp_server", message)
    } else if message.contains("no oauth_ref") || message.contains("needs a client id") {
        refused(400, "sign_in_not_configured", message)
    } else {
        refused(502, "sign_in_discovery_failed", message)
    }
}

fn check(message: String) -> Refused {
    match message.as_str() {
        "check_in_progress" => refused(409, "check_in_progress", message),
        m if m.contains("needs sign-in") => refused(409, "needs_sign_in", message),
        m if m.contains("needs review") || m.contains("switched off") => {
            refused(409, "not_startable", message)
        }
        m if m.starts_with("unknown MCP server") => refused(404, "unknown_mcp_server", message),
        _ => refused(502, "check_failed", message),
    }
}

fn add(state: &Arc<ChannelState>, body: &Json) -> Result<(u16, Json), Refused> {
    let config = body.get("config").cloned().unwrap_or(Json::Null);
    let digest = body.get("consent_digest").and_then(Json::as_str);
    let replace = body.get("replace").and_then(Json::as_bool).unwrap_or(false);
    let saved = install::add(&state.app_data, &config, digest, replace)?;
    state.mcp.close_server(&saved.name).map_err(other)?;
    Ok((
        201,
        Json::object(vec![
            ("name", Json::string(&saved.name)),
            ("state", Json::string("configured")),
            ("next", Json::string("verify")),
        ]),
    ))
}

fn import(state: &Arc<ChannelState>, body: &Json) -> Result<(u16, Json), Refused> {
    let document = body.get("document").cloned().unwrap_or(Json::Null);
    let plan = mcp::import::plan(&state.app_data, &document);
    let view = mcp::import::plan_json(&plan);
    if body.get("dry_run").and_then(Json::as_bool).unwrap_or(true) {
        return Ok((200, view));
    }
    if !plan.errors.is_empty() {
        return Err(Refused {
            status: 422,
            code: "import_has_errors",
            message: "nothing was imported; fix or remove the listed entries".to_string(),
            preview: Some(view),
        });
    }
    let credentials = state.mcp.credential_store();
    mcp::import::commit(&state.app_data, credentials.as_ref(), &plan)
        .map_err(|e| refused(500, "import_failed", e))?;
    Ok((201, view))
}

fn remove(
    state: &Arc<ChannelState>,
    request: &Request,
    name: &str,
) -> Result<(u16, Json), Refused> {
    state.mcp.close_server(name).map_err(other)?;
    let forget_all = request.query_value("forget_credentials") == Some("true");
    let credentials = state.mcp.credential_store();
    let forget = |reference: &str| credentials.mcp_credential_remove(reference);
    let forget: Option<install::Forget<'_>> = if forget_all { Some(&forget) } else { None };
    install::remove(&state.app_data, name, forget).map(|view| (200, view))
}
