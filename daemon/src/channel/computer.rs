//! Computer use routes for the person's screens (Figma AG, AH). Behind the
//! daemon's bearer token like every C1 route; the agent bridge offers none
//! of them, so an assistant can neither grant itself a browser nor stop or
//! clear one.
//!
//! - `GET /v1/computer/diagnostics`, `POST /v1/computer/diagnostics/refresh`
//! - `GET /v1/computer/sessions`, `POST /v1/computer/sessions/{agent}/stop`
//! - `POST /v1/computer/sessions/{agent}/{takeover,handback,pause,resume,input}`
//! - `GET /v1/computer/sessions/{agent}/live`
//! - `GET`/`PUT /v1/agents/{agent}/computer`,
//!   `POST /v1/agents/{agent}/computer/profile/clear`
//! - `GET /v1/runs/{run}/screen`

use std::net::TcpStream;
use std::sync::Arc;

use crate::bots::config::{BotConfig, load_optional, validate_bot_id};
use crate::computer::catalog;
use crate::json::Json;

use super::ChannelState;
use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};

type Reply = Option<Result<(), String>>;

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Reply {
    let method = request.method.as_str();
    match parts {
        ["v1", "computer", "diagnostics"] if method == "GET" => {
            Some(send(stream, 200, &state.computer.diagnostics()))
        }
        ["v1", "computer", "diagnostics", "refresh"] if method == "POST" => {
            Some(send(stream, 200, &state.computer.refresh()))
        }
        ["v1", "computer", "sessions"] if method == "GET" => {
            Some(send(stream, 200, &state.computer.sessions()))
        }
        ["v1", "computer", "sessions", agent, "stop"] if method == "POST" => {
            Some(stop(state, agent, stream))
        }
        ["v1", "computer", "sessions", agent, action] => {
            super::computer_live::route(state, request, agent, action, stream)
        }
        ["v1", "agents", agent, "computer"] => Some(match method {
            "GET" => access(state, agent, stream),
            "PUT" => change(state, request, agent, stream),
            _ => fail(stream, 405, "method_not_allowed", "use GET or PUT"),
        }),
        ["v1", "agents", agent, "computer", "profile", "clear"] if method == "POST" => {
            Some(clear(state, request, agent, stream))
        }
        ["v1", "agents", agent, "computer", "sites"] if method == "POST" => {
            Some(super::computer_sites::add(state, request, agent, stream))
        }
        ["v1", "agents", agent, "computer", "sites", "remove"] if method == "POST" => {
            Some(super::computer_sites::remove(state, request, agent, stream))
        }
        ["v1", "agents", _, "computer", ..] => Some(fail(
            stream,
            405,
            "method_not_allowed",
            "no such computer route or method",
        )),
        ["v1", "runs", run, "screen"] if method == "GET" => Some(screen(state, run, stream)),
        ["v1", "computer", "grants"] if method == "GET" => Some(send(
            stream,
            200,
            &Json::Array(state.agent_gate.run_grants()),
        )),
        ["v1", "computer", "grants", run, "end"] if method == "POST" => {
            Some(end_grant(state, run, stream))
        }
        ["v1", "computer", ..] => Some(fail(stream, 404, "not_found", "no such computer route")),
        _ => None,
    }
}

fn send(stream: &mut TcpStream, status: u16, value: &Json) -> Result<(), String> {
    respond(stream, status, value);
    Ok(())
}

fn fail(
    stream: &mut TcpStream,
    status: u16,
    code: &str,
    message: impl Into<String>,
) -> Result<(), String> {
    respond_problem(stream, status, Problem::new(code, message));
    Ok(())
}

fn key(request: &Request) -> Option<&str> {
    request
        .header("idempotency-key")
        .filter(|key| key.len() >= 8)
}

fn end_grant(state: &Arc<ChannelState>, run: &str, stream: &mut TcpStream) -> Result<(), String> {
    let valid = !run.is_empty()
        && run.len() <= 80
        && run
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if !valid {
        return fail(stream, 400, "invalid_run_id", "not a run id");
    }
    let ended = state.agent_gate.end_run_grant(run);
    send(
        stream,
        200,
        &Json::object(vec![("ended", Json::from(ended))]),
    )
}

fn stop(state: &Arc<ChannelState>, agent: &str, stream: &mut TcpStream) -> Result<(), String> {
    if validate_bot_id(agent).is_err() {
        return fail(stream, 400, "invalid_agent_id", "not an assistant id");
    }
    let stopped = state.computer.stop(agent);
    send(
        stream,
        200,
        &Json::object(vec![("stopped", Json::from(stopped))]),
    )
}

pub(super) fn has_browser(tools: &[String]) -> bool {
    tools.iter().any(|tool| {
        tool.strip_prefix("hutch.")
            .is_some_and(|name| catalog::NAMES.contains(&name))
    })
}

fn view(state: &Arc<ChannelState>, agent: &str, bot: &BotConfig) -> Json {
    let (sites, unavailable) = super::computer_sites::allowed_sites(state, bot);
    Json::object(vec![
        ("agent_id", Json::string(agent)),
        ("browser", Json::from(has_browser(&bot.tools))),
        ("desktop", Json::from(false)),
        ("level", Json::from(0u64)),
        ("profile", state.computer.profile(agent)),
        ("allowed_sites", sites),
        ("policy_unavailable", unavailable),
        ("outside_list", Json::string("refused")),
    ])
}

fn bot_of(state: &Arc<ChannelState>, agent: &str) -> Result<Option<BotConfig>, String> {
    load_optional(&state.app_data, agent)
}

fn access(state: &Arc<ChannelState>, agent: &str, stream: &mut TcpStream) -> Result<(), String> {
    match bot_of(state, agent) {
        Ok(Some(bot)) => send(stream, 200, &view(state, agent, &bot)),
        Ok(None) => fail(
            stream,
            404,
            "unknown_agent",
            format!("no assistant {agent}"),
        ),
        Err(error) => fail(stream, 502, "bot_config_unavailable", error),
    }
}

/// `{"browser": bool}` grants or removes the browser tools; the other
/// tools stay as they are. `{"desktop": true}` is refused: level 1 is not
/// in this version.
fn change(
    state: &Arc<ChannelState>,
    request: &Request,
    agent: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let Some(key) = key(request) else {
        return fail(
            stream,
            400,
            "idempotency_key_required",
            "Idempotency-Key is required",
        );
    };
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, "invalid_json", error.to_string()),
    };
    let Some(fields) = body.as_object() else {
        return fail(stream, 400, "invalid_body", "send an object");
    };
    if let Some((name, _)) = fields
        .iter()
        .find(|(name, _)| name != "browser" && name != "desktop")
    {
        return fail(stream, 400, "invalid_body", format!("unknown field {name}"));
    }
    match body.get("desktop") {
        Some(Json::Bool(true)) => {
            return fail(
                stream,
                422,
                "desktop_not_available",
                "agents working on your own screen and apps (level 1) is not in this version",
            );
        }
        Some(Json::Bool(false)) | None => {}
        Some(_) => {
            return fail(stream, 400, "invalid_body", "desktop must be true or false");
        }
    }
    let Some(browser) = body.get("browser").and_then(Json::as_bool) else {
        return fail(
            stream,
            422,
            "invalid_field",
            "browser must be true or false",
        );
    };
    grant(state, agent, key, browser, stream)
}

/// Saves the browser tools into the assistant's tools, once per key. The
/// replay check, tool list read, patch and record are serialized with the
/// scheduler so two callers with one key cannot interleave.
fn grant(
    state: &Arc<ChannelState>,
    agent: &str,
    key: &str,
    browser: bool,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let _guard = state.scheduler_guard();
    let bot = match bot_of(state, agent) {
        Ok(Some(bot)) => bot,
        Ok(None) => {
            return fail(
                stream,
                404,
                "unknown_agent",
                format!("no assistant {agent}"),
            );
        }
        Err(error) => return fail(stream, 502, "bot_config_unavailable", error),
    };
    let replay = format!("computer:{agent}:{key}");
    let seen = state
        .bot_keys
        .lock()
        .is_ok_and(|keys| keys.contains_key(&replay));
    if seen {
        return send(stream, 200, &view(state, agent, &bot));
    }
    let mut next: Vec<String> = bot
        .tools
        .iter()
        .filter(|tool| !has_browser(std::slice::from_ref(tool)))
        .cloned()
        .collect();
    if browser {
        next.extend(catalog::NAMES.iter().map(|name| format!("hutch.{name}")));
    }
    let patch = Json::object(vec![(
        "tools",
        Json::Array(next.iter().map(Json::string).collect()),
    )]);
    if let Err(error) = crate::bots::patch_from_json(&state.app_data, agent, &patch) {
        return fail(stream, 422, error.code, error.message);
    }
    if let Ok(mut keys) = state.bot_keys.lock() {
        keys.insert(replay, agent.to_string());
    }
    let Ok(Some(updated)) = bot_of(state, agent) else {
        return fail(
            stream,
            502,
            "bot_config_unavailable",
            "the assistant config could not be read back",
        );
    };
    send(stream, 200, &view(state, agent, &updated))
}

fn clear(
    state: &Arc<ChannelState>,
    request: &Request,
    agent: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if key(request).is_none() {
        return fail(
            stream,
            400,
            "idempotency_key_required",
            "Idempotency-Key is required",
        );
    }
    if validate_bot_id(agent).is_err() {
        return fail(stream, 400, "invalid_agent_id", "not an assistant id");
    }
    match state.computer.clear_profile(agent) {
        Ok(cleared) => send(
            stream,
            200,
            &Json::object(vec![("cleared", Json::from(cleared))]),
        ),
        Err((status, code, message)) => fail(stream, status, &code, message),
    }
}

fn screen(state: &Arc<ChannelState>, run: &str, stream: &mut TcpStream) -> Result<(), String> {
    let detail = match state.store.run(run) {
        Ok(Some(detail)) => detail,
        Ok(None) => return fail(stream, 404, "run_not_found", "run not found"),
        Err(error) => return fail(stream, 502, "store_unavailable", error.to_string()),
    };
    if state.private.is_private(run) {
        let empty = Json::object(vec![
            ("run_id", Json::string(run)),
            ("private", Json::from(true)),
            ("pictures", Json::from(false)),
            ("rows", Json::Array(Vec::new())),
        ]);
        return send(stream, 200, &empty);
    }
    send(stream, 200, &crate::computer::screen::screen(&detail))
}
