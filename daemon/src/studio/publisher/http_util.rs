//! Shared HTTP helpers for the publishing adapters: error classification that
//! never includes request credentials and header lookup.

use crate::json::Json;
use crate::provider::{BinaryHttpRequest, HttpRequest, HttpTransport};

use super::{PublishError, PublishErrorKind};

type HttpReply = (u16, Vec<(String, String)>, String);

pub fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// Classify a non-success provider response. The body is truncated and left
/// unmodified; the service scrubs saved secrets before storing or returning it.
pub fn adapter_error(provider: &str, status: u16, body: &str) -> PublishError {
    let excerpt: String = body.chars().take(240).collect();
    let message = format!("{provider} returned HTTP {status}: {excerpt}");
    let mut error = match status {
        429 => PublishError::new(PublishErrorKind::RateLimited, "rate_limited", message),
        500..=599 => {
            PublishError::new(PublishErrorKind::Transient, "provider_unavailable", message)
        }
        401 => PublishError::auth("reauth_required", message),
        403 => PublishError::new(PublishErrorKind::AuthRequired, "permission_denied", message),
        400..=499 => PublishError::new(PublishErrorKind::Permanent, "provider_rejected", message),
        _ => PublishError::new(PublishErrorKind::Permanent, "provider_error", message),
    };
    if let Some(seconds) = retry_after_hint(body) {
        error.retry_after_seconds = Some(seconds);
        error.kind = PublishErrorKind::RateLimited;
    }
    error
}

fn retry_after_hint(body: &str) -> Option<u64> {
    let value = crate::json::parse(body).ok()?;
    let retry = value.get("retry_after").and_then(Json::as_u64).or_else(|| {
        value
            .get("data")
            .and_then(|data| data.get("retry_after"))
            .and_then(Json::as_u64)
    });
    retry.map(|seconds| seconds.clamp(1, 86_400))
}

/// Honor a numeric `Retry-After` response header on rate-limit or transient
/// failures so scheduler backoff waits at least as long as the provider asks.
pub fn apply_retry_after(error: &mut PublishError, headers: &[(String, String)]) {
    let Some(value) = header_value(headers, "retry-after") else {
        return;
    };
    let Ok(seconds) = value.trim().parse::<u64>() else {
        return;
    };
    if !matches!(
        error.kind,
        PublishErrorKind::RateLimited | PublishErrorKind::Transient
    ) {
        return;
    }
    let seconds = seconds.clamp(1, 86_400);
    error.retry_after_seconds = Some(
        error
            .retry_after_seconds
            .map_or(seconds, |existing| existing.max(seconds)),
    );
    error.kind = PublishErrorKind::RateLimited;
}

pub fn json_post(
    transport: &dyn HttpTransport,
    url: &str,
    headers: Vec<(String, String)>,
    body: &Json,
) -> Result<(u16, Json), PublishError> {
    let request = HttpRequest {
        method: "POST".to_string(),
        url: url.to_string(),
        headers,
        body: Some(body.to_string()),
    };
    let response = transport.send(&request).map_err(|error| {
        PublishError::new(
            PublishErrorKind::Transient,
            "transport_error",
            format!("request failed: {error}"),
        )
    })?;
    let parsed = crate::json::parse(&response.body).unwrap_or(Json::Null);
    Ok((response.status, parsed))
}

pub fn request_with_headers(
    transport: &dyn HttpTransport,
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> Result<HttpReply, PublishError> {
    let request = BinaryHttpRequest {
        method: method.to_string(),
        url: url.to_string(),
        headers,
        body,
    };
    transport
        .send_bytes_with_headers(&request)
        .map(|(response, headers)| (response.status, headers, response.body))
        .map_err(|error| {
            PublishError::new(
                PublishErrorKind::Transient,
                "transport_error",
                format!("{method} request failed: {error}"),
            )
        })
}

pub fn form_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn form_post(
    transport: &dyn HttpTransport,
    url: &str,
    headers: Vec<(String, String)>,
    fields: &[(&str, &str)],
) -> Result<(u16, Json), PublishError> {
    let body = fields
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let request = HttpRequest {
        method: "POST".to_string(),
        url: url.to_string(),
        headers,
        body: Some(body),
    };
    let response = transport.send(&request).map_err(|error| {
        PublishError::new(
            PublishErrorKind::Transient,
            "transport_error",
            format!("request failed: {error}"),
        )
    })?;
    let parsed = crate::json::parse(&response.body).unwrap_or(Json::Null);
    Ok((response.status, parsed))
}

pub fn bearer_headers(token: &str, extra: Vec<(&str, &str)>) -> Vec<(String, String)> {
    let mut headers = vec![("Authorization".to_string(), format!("Bearer {token}"))];
    for (name, value) in extra {
        headers.push((name.to_string(), value.to_string()));
    }
    headers
}

pub fn json_string(value: &Json, path: &[&str]) -> Option<String> {
    let mut current = value;
    for key in path {
        current = current.get(key)?;
    }
    current.as_str().map(str::to_string)
}
