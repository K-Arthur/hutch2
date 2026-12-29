//! Reading a computer approval's redacted PNG from the paired daemon.

use serde_json::Value;

use crate::c1::ApiError;
use crate::daemon_client;

pub(crate) fn approval_screenshot(
    base_url: &str,
    token: &str,
    approval_id: &str,
) -> Result<Vec<u8>, ApiError> {
    let valid = !approval_id.is_empty()
        && approval_id.len() <= 128
        && approval_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if !valid {
        return Err(crate::c1::invalid("the approval id is malformed"));
    }
    if approval_id.starts_with("private-") {
        return Err(ApiError::Problem {
            status: 404,
            code: "screenshot_not_found".to_string(),
            message: "private runs never have a picture".to_string(),
        });
    }
    let path = format!("/v1/approvals/{approval_id}/screenshot");
    let (status, content_type, bytes) =
        daemon_client::request_bytes(base_url, &path, token).map_err(ApiError::Unreachable)?;
    if status >= 400 {
        return Err(problem_from_bytes(status, &bytes));
    }
    if !content_type.to_ascii_lowercase().starts_with("image/png")
        || bytes.is_empty()
        || bytes.len() > 8 * 1024 * 1024
    {
        return Err(ApiError::Problem {
            status: 502,
            code: "invalid_picture".to_string(),
            message: "the daemon did not return a PNG picture".to_string(),
        });
    }
    Ok(bytes)
}

fn problem_from_bytes(status: u16, bytes: &[u8]) -> ApiError {
    let value: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
    ApiError::Problem {
        status,
        code: value
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("http_error")
            .to_string(),
        message: value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the daemon refused the request")
            .to_string(),
    }
}
