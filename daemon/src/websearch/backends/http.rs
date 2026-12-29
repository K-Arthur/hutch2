//! Shared HTTP, error mapping and redaction for search backends.

use crate::json::{self, Json};
use crate::provider::http::{HttpRequest, HttpTransport};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchBackendError {
    pub code: String,
    pub status: Option<u16>,
    pub message: String,
    pub retryable: bool,
    pub retry_after_s: Option<u64>,
}

impl SearchBackendError {
    pub fn invalid(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            status: None,
            message: message.into(),
            retryable: false,
            retry_after_s: None,
        }
    }

    pub fn auth(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            status: Some(401),
            message: message.into(),
            retryable: false,
            retry_after_s: None,
        }
    }

    pub fn message(&self) -> String {
        let mut text = format!("{}: {}", self.code, self.message);
        if let Some(seconds) = self.retry_after_s {
            text.push_str(&format!(" (retry after {seconds}s)"));
        }
        if self.retryable {
            text.push_str(" [retryable]");
        }
        text
    }
}

pub type SearchJsonReply = (u16, Vec<(String, String)>, Json);

pub(super) fn send_json(
    transport: &dyn HttpTransport,
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: Option<&Json>,
    provider: &str,
    api_key: &str,
) -> Result<SearchJsonReply, SearchBackendError> {
    let request = HttpRequest {
        method: method.to_string(),
        url: url.to_string(),
        headers,
        body: body.map(|value| value.to_string()),
    };
    let (response, response_headers) =
        transport
            .send_with_headers(&request)
            .map_err(|error| SearchBackendError {
                code: "search_network_error".to_string(),
                status: None,
                message: format!(
                    "{provider} search request failed: {}",
                    redact(&error, api_key)
                ),
                retryable: true,
                retry_after_s: None,
            })?;
    let parsed = json::parse(&response.body).ok();
    if !(200..300).contains(&response.status) {
        return Err(http_error(
            provider,
            response.status,
            &response_headers,
            parsed.as_ref(),
            &response.body,
            api_key,
        ));
    }
    let Some(parsed) = parsed else {
        return Err(SearchBackendError::invalid(
            "search_invalid_response",
            format!(
                "{provider} returned non-JSON body ({} bytes)",
                response.body.len()
            ),
        ));
    };
    Ok((response.status, response_headers, parsed))
}

fn http_error(
    provider: &str,
    status: u16,
    headers: &[(String, String)],
    body: Option<&Json>,
    raw: &str,
    api_key: &str,
) -> SearchBackendError {
    let detail = body
        .and_then(error_detail)
        .unwrap_or_else(|| raw.chars().take(200).collect());
    let message = redact(&detail, api_key);
    let retry_after_s = retry_after(headers);
    let (code, retryable) = match status {
        400 | 422 => ("search_invalid_request", false),
        401 | 403 => ("search_auth_failed", false),
        404 => ("search_not_found", false),
        408 | 425 => ("search_timeout", true),
        429 => ("search_rate_limited", true),
        500..=599 => ("search_provider_unavailable", true),
        _ => ("search_provider_error", false),
    };
    SearchBackendError {
        code: code.to_string(),
        status: Some(status),
        message: format!("{provider} rejected the search request ({status}): {message}"),
        retryable,
        retry_after_s,
    }
}

fn error_detail(body: &Json) -> Option<String> {
    let candidate = body
        .get("error")
        .and_then(|error| error.get("message").or(Some(error)))
        .or_else(|| body.get("message"))
        .or_else(|| body.get("detail"));
    match candidate {
        Some(Json::String(text)) => Some(text.clone()),
        Some(other) => Some(other.to_string()),
        None => None,
    }
}

fn retry_after(headers: &[(String, String)]) -> Option<u64> {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
        .and_then(|(_, value)| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
}

pub(super) fn redact(text: &str, api_key: &str) -> String {
    if api_key.is_empty() {
        return text.to_string();
    }
    let cleaned = text.replace(api_key, "[redacted]");
    cleaned.chars().take(300).collect()
}

/// Percent-encode one query parameter value.
pub(super) fn encode_query(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
