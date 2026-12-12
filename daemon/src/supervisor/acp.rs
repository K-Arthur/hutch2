use crate::json::{self, Json, JsonError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

#[derive(Clone, Debug)]
pub enum AcpMessage {
    Response {
        id: u64,
        result: Option<Json>,
        error: Option<RpcError>,
    },
    Notification,
    Other,
}

pub fn parse_message(line: &str) -> Result<AcpMessage, JsonError> {
    let value = json::parse(line)?;
    let Some(_entries) = value.as_object() else {
        return Ok(AcpMessage::Other);
    };
    let Some(id) = value.get("id").and_then(Json::as_u64) else {
        if value.get("method").and_then(Json::as_str).is_some() {
            return Ok(AcpMessage::Notification);
        }
        return Ok(AcpMessage::Other);
    };
    let result = value.get("result").cloned();
    let error = value.get("error").and_then(parse_rpc_error);
    Ok(AcpMessage::Response { id, result, error })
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

pub fn initialize_params() -> Json {
    Json::object(vec![
        ("protocolVersion", Json::from(1)),
        ("clientCapabilities", Json::object(vec![])),
    ])
}

pub fn session_new_params(agent_alias: &str) -> Json {
    Json::object(vec![("agentAlias", Json::string(agent_alias))])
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
                assert_eq!(id, 7);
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
}
