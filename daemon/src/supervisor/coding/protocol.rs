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

pub fn parse_incoming(line: &str) -> Result<(Json, Incoming), JsonError> {
    let value = json::parse(line)?;
    let Some(_) = value.as_object() else {
        return Ok((value, Incoming::Other));
    };
    let method = value
        .get("method")
        .and_then(Json::as_str)
        .map(str::to_string);
    if let Some(method) = method {
        let params = value.get("params").cloned().unwrap_or(Json::Null);
        let id = value.get("id").filter(|id| **id != Json::Null).cloned();
        if let Some(id) = id {
            return Ok((value, Incoming::Request { id, method, params }));
        }
        return Ok((value, Incoming::Notification { method, params }));
    }
    if let Some(id) = value.get("id").cloned() {
        let result = value.get("result").cloned();
        let error = value.get("error").cloned();
        return Ok((value, Incoming::Response { id, result, error }));
    }
    Ok((value, Incoming::Other))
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

pub fn initialize_params() -> Json {
    Json::object(vec![
        ("protocolVersion", Json::from(1)),
        ("clientCapabilities", Json::object(vec![])),
    ])
}

pub fn session_new_params(cwd: &Path) -> Json {
    Json::object(vec![
        ("cwd", Json::string(cwd.to_string_lossy())),
        ("mcpServers", Json::Array(Vec::new())),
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

pub fn describe_outbound_request(method: &str) -> String {
    match method {
        "initialize" | "session/new" => {
            format!("{method} request: protocol handshake; no C3 event type")
        }
        "session/cancel" => {
            "session/cancel request: cancel requested; cancellation acknowledgement is not completion"
                .to_string()
        }
        "session/close" => "session/close request: protocol teardown; no C3 event type".to_string(),
        other => format!("{other} request: protocol message; no C3 event type"),
    }
}

pub fn describe_inbound_response(method: &str) -> String {
    match method {
        "initialize" | "session/new" => {
            format!("{method} response: protocol handshake; no C3 event type")
        }
        "session/cancel" => {
            "session/cancel response: cancel acknowledgement; not completion".to_string()
        }
        "session/close" => {
            "session/close response: protocol teardown; no C3 event type".to_string()
        }
        other => format!("{other} response: no C3 event type"),
    }
}

pub fn permission_response(id: &Json, params: &Json, allow: bool) -> Json {
    let option = select_option(params, allow);
    let outcome = match option {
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
        ["allow_once", "allow-once", "allow_always", "allow-always"]
    } else {
        [
            "reject_once",
            "reject-once",
            "reject_always",
            "reject-always",
        ]
    };
    for kind in wanted {
        for option in options {
            let id = option.get("optionId").and_then(Json::as_str);
            let option_kind = option.get("kind").and_then(Json::as_str);
            if id.is_some() && option_kind == Some(kind) {
                return id.map(str::to_string);
            }
            if let Some(id) = id
                && (id == kind || id.contains(kind))
            {
                return Some(id.to_string());
            }
        }
    }
    for option in options {
        let id = option.get("optionId").and_then(Json::as_str)?;
        let lower = id.to_ascii_lowercase();
        if allow && (lower.contains("allow") || lower.contains("approve")) {
            return Some(id.to_string());
        }
        if !allow && (lower.contains("reject") || lower.contains("deny")) {
            return Some(id.to_string());
        }
    }
    None
}
