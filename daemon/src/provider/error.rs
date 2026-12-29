//! Normalized provider errors and retry policy.
//!
//! HTTP/provider failures map to stable classes, retryability and fallback
//! triggers. Retries are bounded and only for transient failures; auth,
//! route-prohibition and request errors fail closed.

use crate::json::Json;

use super::request::FallbackTrigger;

mod http;
mod retry;
pub use http::{
    normalize_http_error, normalize_http_error_with_headers, normalize_transport_error,
};
pub use retry::{RetryClass, RetryPolicy, parse_retry_after};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderErrorKind {
    AuthMissing,
    KeyRefused,
    RouteProhibited,
    PlanUsageLimit,
    RateLimited,
    ContextLength,
    InvalidRequest,
    VisionNotSupported,
    NotFound,
    ModelUnavailable,
    Conflict,
    RequestTooLarge,
    Timeout,
    Unavailable,
    MetadataUnavailable,
    Unknown,
}

impl ProviderErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthMissing => "provider_auth_missing",
            Self::KeyRefused => "provider_key_refused",
            Self::RouteProhibited => "route_prohibited",
            Self::PlanUsageLimit => "plan_usage_limit",
            Self::RateLimited => "rate_limited",
            Self::ContextLength => "context_length",
            Self::InvalidRequest => "provider_invalid_request",
            Self::VisionNotSupported => "vision_not_supported",
            Self::NotFound => "provider_not_found",
            Self::ModelUnavailable => "provider_model_unavailable",
            Self::Conflict => "provider_conflict",
            Self::RequestTooLarge => "provider_request_too_large",
            Self::Timeout => "provider_timeout",
            Self::Unavailable => "provider_unavailable",
            Self::MetadataUnavailable => "provider_metadata_unavailable",
            Self::Unknown => "provider_error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderErrorInfo {
    pub kind: ProviderErrorKind,
    pub message: String,
    pub retryable: bool,
    pub billing: bool,
    pub trigger: Option<FallbackTrigger>,
    pub http_status: Option<u16>,
    /// Parsed `Retry-After` delay in seconds when the provider supplied one.
    pub retry_after_seconds: Option<u64>,
}

impl ProviderErrorInfo {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("code", Json::string(self.kind.as_str())),
            ("message", Json::string(&self.message)),
            ("retryable", Json::from(self.retryable)),
            ("http_status", Json::from(self.http_status)),
            ("retry_after_seconds", Json::from(self.retry_after_seconds)),
        ])
    }
}

/// Normalize an HTTP error from a provider call while keeping the human
/// message shape existing setup and router paths display.
#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
