//! Hand-written ACP JSON-RPC 2.0 wire helpers (newline-delimited stdio).
//!
//! Both OpenCode and Command Code speak ACP protocol 1. We parse only the
//! envelope here; capability negotiation lives in `caps.rs` and engine-specific
//! model/mode mapping lives in the adapters.

use std::path::Path;

use crate::json::{self, Json, JsonError};

#[derive(Clone, Debug)]
pub enum Incoming {
    Response {
        id: Json,
        result: Option<Json>,
        error: Option<Json>,
    },
    Request {
        id: Json,
        method: String,
        params: Json,
    },
    Notification {
        method: String,
        params: Json,
    },
    Other,
}

pub fn parse_incoming(line: &str) -> Result<Incoming, JsonError> {
    let value = json::parse(line)?;
    if value.as_object().is_none() {
        return Ok(Incoming::Other);
    }
    if let Some(method) = value.get("method").and_then(Json::as_str) {
        let params = value.get("params").cloned().unwrap_or(Json::Null);
        let id = value.get("id").filter(|id| **id != Json::Null).cloned();
        return Ok(match id {
            Some(id) => Incoming::Request {
                id,
                method: method.to_string(),
                params,
            },
            None => Incoming::Notification {
                method: method.to_string(),
                params,
            },
        });
    }
    if let Some(id) = value.get("id").cloned() {
        return Ok(Incoming::Response {
            id,
            result: value.get("result").cloned(),
            error: value.get("error").cloned(),
        });
    }
    Ok(Incoming::Other)
}

pub fn request_value(id: u64, method: &str, params: Json) -> Json {
    Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("id", Json::from(id)),
        ("method", Json::string(method)),
        ("params", params),
    ])
}

pub fn response_value(id: &Json, result: Json) -> Json {
    Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("id", id.clone()),
        ("result", result),
    ])
}

pub fn error_response_value(id: &Json, code: i64, message: &str) -> Json {
    Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("id", id.clone()),
        (
            "error",
            Json::object(vec![
                ("code", Json::from(code)),
                ("message", Json::string(message)),
            ]),
        ),
    ])
}

/// Client capabilities advertised to engines. We do not implement ACP
/// filesystem or terminal methods, so the engine keeps using its own tools
/// inside the workspace boundary Hutch enforces through permission calls.
pub fn initialize_params() -> Json {
    Json::object(vec![
        ("protocolVersion", Json::from(1)),
        ("clientCapabilities", Json::object(vec![])),
    ])
}

pub fn session_new_params(cwd: &Path, mcp_servers: Vec<Json>) -> Json {
    Json::object(vec![
        ("cwd", Json::string(cwd.to_string_lossy())),
        ("mcpServers", Json::Array(mcp_servers)),
    ])
}

pub fn session_load_params(cwd: &Path, session_id: &str, mcp_servers: Vec<Json>) -> Json {
    Json::object(vec![
        ("sessionId", Json::string(session_id)),
        ("cwd", Json::string(cwd.to_string_lossy())),
        ("mcpServers", Json::Array(mcp_servers)),
    ])
}

pub fn session_prompt_params(session_id: &str, prompt: &str) -> Json {
    Json::object(vec![
        ("sessionId", Json::string(session_id)),
        (
            "prompt",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string("text")),
                ("text", Json::string(prompt)),
            ])]),
        ),
    ])
}

pub fn session_ref_params(session_id: &str) -> Json {
    Json::object(vec![("sessionId", Json::string(session_id))])
}

pub fn set_mode_params(session_id: &str, mode_id: &str) -> Json {
    Json::object(vec![
        ("sessionId", Json::string(session_id)),
        ("modeId", Json::string(mode_id)),
    ])
}

pub fn set_config_params(session_id: &str, config_id: &str, value: &str) -> Json {
    Json::object(vec![
        ("sessionId", Json::string(session_id)),
        ("configId", Json::string(config_id)),
        ("value", Json::string(value)),
    ])
}

pub fn session_id_from(params: &Json) -> Option<&str> {
    params
        .get("sessionId")
        .or_else(|| params.get("session_id"))
        .and_then(Json::as_str)
}

pub fn error_text(error: &Json) -> String {
    let message = error
        .get("message")
        .and_then(Json::as_str)
        .unwrap_or("ACP request failed");
    let code = error.get("code").and_then(Json::as_i64);
    match code {
        Some(code) => format!("{message} ({code})"),
        None => message.to_string(),
    }
}

/// Chooses one permission option. Hutch never selects a rememberable
/// `allow_always` or `reject_always` option, even when an engine offers one.
pub fn permission_response(id: &Json, params: &Json, allow: bool) -> Json {
    let outcome = match select_option(params, allow) {
        Some(option_id) => Json::object(vec![
            ("outcome", Json::string("selected")),
            ("optionId", Json::string(option_id)),
        ]),
        None => Json::object(vec![("outcome", Json::string("cancelled"))]),
    };
    response_value(id, Json::object(vec![("outcome", outcome)]))
}

fn select_option(params: &Json, allow: bool) -> Option<String> {
    let options = params.get("options").and_then(Json::as_array)?;
    let wanted = if allow {
        ["allow_once", "allow-once"]
    } else {
        ["reject_once", "reject-once"]
    };
    for kind in wanted {
        for option in options {
            let option_kind = option.get("kind").and_then(Json::as_str);
            let option_id = option.get("optionId").and_then(Json::as_str);
            if option_kind == Some(kind)
                && let Some(option_id) = option_id
            {
                return Some(option_id.to_string());
            }
        }
    }
    for option in options {
        let Some(option_id) = option.get("optionId").and_then(Json::as_str) else {
            continue;
        };
        let lower = option_id.to_ascii_lowercase();
        let matches = if allow {
            lower.contains("allow") || lower.contains("approve")
        } else {
            lower.contains("reject") || lower.contains("deny")
        };
        if matches && !lower.contains("always") {
            return Some(option_id.to_string());
        }
    }
    None
}
