//! Normalized generation errors with route status mapping.

use crate::json::Json;
use crate::media::RouteError;

#[derive(Clone, Debug, PartialEq)]
pub struct GenError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub retryable: bool,
    pub retry_after_s: Option<u64>,
}

impl GenError {
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_string(),
            message: message.into(),
            retryable: false,
            retry_after_s: None,
        }
    }

    pub fn invalid(code: &str, message: impl Into<String>) -> Self {
        Self::new(400, code, message)
    }

    pub fn auth(code: &str, message: impl Into<String>) -> Self {
        Self::new(401, code, message)
    }

    pub fn unavailable(code: &str, message: impl Into<String>) -> Self {
        Self::new(502, code, message).retryable_flag(true)
    }

    pub fn rate_limited(message: impl Into<String>, retry_after_s: Option<u64>) -> Self {
        Self {
            status: 429,
            code: "generation_rate_limited".to_string(),
            message: message.into(),
            retryable: true,
            retry_after_s,
        }
    }

    pub fn retryable_flag(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }

    pub fn to_route(&self) -> RouteError {
        (self.status, self.code.clone(), self.message.clone())
    }

    pub fn to_job_error(&self) -> Json {
        Json::object(vec![
            ("code", Json::string(&self.code)),
            ("message", Json::string(&self.message)),
            ("retryable", Json::from(self.retryable)),
        ])
    }
}

impl From<GenError> for RouteError {
    fn from(error: GenError) -> Self {
        error.to_route()
    }
}

pub fn map_status(
    status: u16,
    provider: &str,
    detail: &str,
    headers: &[(String, String)],
) -> GenError {
    let retry_after = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
        .and_then(|(_, value)| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0);
    let detail: String = detail.chars().take(240).collect();
    match status {
        400 | 404 | 422 => GenError::new(
            400,
            "provider_rejected_request",
            format!("{provider} rejected parameters ({status}): {detail}"),
        ),
        401 | 403 => GenError::auth(
            "provider_auth_failed",
            format!("{provider} rejected the credential ({status})"),
        ),
        408 | 425 => GenError::unavailable(
            "provider_timeout",
            format!("{provider} timed out ({status})"),
        ),
        409 => GenError::new(
            409,
            "provider_conflict",
            format!("{provider} reported a conflict: {detail}"),
        ),
        413 => GenError::new(
            413,
            "provider_payload_too_large",
            format!("{provider} rejected the payload size"),
        ),
        429 => {
            let message = match retry_after {
                Some(seconds) => {
                    format!("{provider} rate limited the request; retry after {seconds}s")
                }
                None => format!("{provider} rate limited the request"),
            };
            GenError::rate_limited(message, retry_after)
        }
        500..=599 => GenError {
            status: 502,
            code: "provider_unavailable".to_string(),
            message: format!("{provider} temporary error ({status}): {detail}"),
            retryable: true,
            retry_after_s: retry_after,
        },
        _ => GenError::new(
            502,
            "provider_error",
            format!("{provider} returned status {status}: {detail}"),
        ),
    }
}

pub fn redact(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.chars().take(400).collect();
    }
    text.replace(secret, "[redacted]")
        .chars()
        .take(400)
        .collect()
}
