use crate::json::{self, Json, JsonError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

#[derive(Clone, Debug)]
pub enum AcpMessage {
    Response {
        id: Json,
        result: Option<Json>,
        error: Option<RpcError>,
    },
    Request {
        id: Json,
        method: String,
        params: Json,
    },
    Notification,
    Other,
}

pub fn parse_message(line: &str) -> Result<AcpMessage, JsonError> {
    let value = json::parse(line)?;
    if value.as_object().is_none() {
        return Ok(AcpMessage::Other);
    }
    if let Some(method) = value.get("method").and_then(Json::as_str) {
        if let Some(id) = value.get("id").filter(|id| **id != Json::Null) {
            return Ok(AcpMessage::Request {
                id: id.clone(),
                method: method.to_string(),
                params: value.get("params").cloned().unwrap_or(Json::Null),
            });
        }
        return Ok(AcpMessage::Notification);
    }
    if let Some(id) = value.get("id") {
        let result = value.get("result").cloned();
        let error = value.get("error").and_then(parse_rpc_error);
        return Ok(AcpMessage::Response {
            id: id.clone(),
            result,
            error,
        });
    }
    Ok(AcpMessage::Other)
}

fn parse_rpc_error(value: &Json) -> Option<RpcError> {
    let code = value.get("code").and_then(Json::as_i64)?;
    let message = value.get("message").and_then(Json::as_str)?.to_string();
    Some(RpcError { code, message })
}

pub fn request(id: u64, method: &str, params: Json) -> String {
    Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("id", Json::from(id)),
        ("method", Json::string(method)),
        ("params", params),
    ])
    .to_string()
}

pub fn response(id: &Json, result: Json) -> String {
    Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("id", id.clone()),
        ("result", result),
    ])
    .to_string()
}

pub fn error_response(id: &Json, code: i64, message: &str) -> String {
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
    .to_string()
}

pub fn initialize_params() -> Json {
    Json::object(vec![
        ("protocolVersion", Json::from(1)),
        ("clientCapabilities", Json::object(vec![])),
    ])
}

/// `cwd`, when given, is the session's file and shell boundary in ZeroClaw.
pub fn session_new_params(agent_alias: &str, cwd: Option<&std::path::Path>) -> Json {
    let mut fields = vec![("agentAlias", Json::string(agent_alias))];
    if let Some(cwd) = cwd {
        fields.push(("cwd", Json::string(cwd.to_string_lossy())));
    }
    Json::object(fields)
}

/// `session/load` reopens a saved session; ZeroClaw replays its history
/// before the response.
pub fn session_load_params(session_id: &str, cwd: Option<&std::path::Path>) -> Json {
    let mut fields = vec![
        ("sessionId", Json::string(session_id)),
        ("mcpServers", Json::Array(Vec::new())),
    ];
    if let Some(cwd) = cwd {
        fields.push(("cwd", Json::string(cwd.to_string_lossy())));
    }
    Json::object(fields)
}

pub fn session_stop_params(session_id: &str) -> Json {
    Json::object(vec![("sessionId", Json::string(session_id))])
}

pub fn session_id(result: &Json) -> Option<String> {
    result
        .get("sessionId")
        .and_then(Json::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_response_with_an_error() {
        let message =
            parse_message(r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32602,"message":"bad"}}"#)
                .expect("parse");
        match message {
            AcpMessage::Response { id, error, .. } => {
                assert_eq!(id.as_u64(), Some(7));
                let error = error.expect("error");
                assert_eq!(error.code, -32602);
                assert_eq!(error.message, "bad");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_a_notification() {
        let message =
            parse_message(r#"{"jsonrpc":"2.0","method":"session/update","params":{"x":1}}"#)
                .expect("parse");
        match message {
            AcpMessage::Notification => {}
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_a_server_request_with_a_string_id() {
        let message = parse_message(
            r#"{"jsonrpc":"2.0","id":"zc-out-0","method":"session/request_permission","params":{"x":1}}"#,
        )
        .expect("parse");
        match message {
            AcpMessage::Request { id, method, params } => {
                assert_eq!(id.as_str(), Some("zc-out-0"));
                assert_eq!(method, "session/request_permission");
                assert_eq!(params.get("x").and_then(Json::as_u64), Some(1));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn builds_newline_framed_requests() {
        let text = request(3, "initialize", initialize_params());
        assert!(!text.contains('\n'));
        let parsed = json::parse(&text).expect("parse request");
        assert_eq!(parsed.get("id").and_then(Json::as_u64), Some(3));
        assert_eq!(
            parsed.get("method").and_then(Json::as_str),
            Some("initialize")
        );
    }

    #[test]
    fn echoes_request_ids_in_responses() {
        let id = Json::string("zc-out-7");
        let text = response(&id, Json::object(vec![("ok", Json::from(true))]));
        let parsed = json::parse(&text).expect("parse response");
        assert_eq!(parsed.get("id").and_then(Json::as_str), Some("zc-out-7"));
        assert_eq!(
            parsed
                .get("result")
                .and_then(|result| result.get("ok"))
                .and_then(Json::as_bool),
            Some(true)
        );
    }
}
