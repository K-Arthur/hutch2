//! Wire protocol helpers shared between the daemon and `hutch-media rpc`.

use serde_json::{Value, json};

use crate::error::EngineError;

pub const PROTOCOL_VERSION: u32 = 1;

pub fn success(result: Value) -> Value {
    json!({"ok": true, "result": result})
}

pub fn failure(error: &EngineError) -> Value {
    json!({"ok": false, "error": error})
}

pub fn error_value(code: &str, message: impl Into<String>) -> Value {
    json!({"ok": false, "error": {"code": code, "message": message.into(), "retryable": false}})
}

pub fn parse_line(line: &str) -> Result<Value, EngineError> {
    let value: Value = serde_json::from_str(line).map_err(|error| {
        EngineError::new("invalid_json", format!("request is not JSON: {error}"))
    })?;
    if !value.is_object() {
        return Err(EngineError::new(
            "invalid_request",
            "request must be a JSON object",
        ));
    }
    Ok(value)
}
