//! HTTP and transport error classification for provider calls.

use super::retry::header_retry_after;
use super::{ProviderErrorInfo, ProviderErrorKind};
use crate::provider::request::FallbackTrigger;

pub fn normalize_http_error(status: u16, body: &str) -> ProviderErrorInfo {
    normalize_http_error_with_headers(status, body, &[])
}

/// Normalize an HTTP error and respect a provider `Retry-After` header.
pub fn normalize_http_error_with_headers(
    status: u16,
    body: &str,
    headers: &[(String, String)],
) -> ProviderErrorInfo {
    let lower = body.to_ascii_lowercase();
    let billing = billing_error(status, &lower);
    let context = (status == 400 || status == 422) && context_error(&lower);
    let vision = lower.contains("vision") || lower.contains("image input");
    let model = model_unavailable_body(status, &lower);
    let kind = classify_http(status, &lower, billing, context, vision, model);
    let trigger = if kind == ProviderErrorKind::ModelUnavailable {
        None
    } else {
        fallback_trigger(status, &lower, billing, context)
    };
    let retryable = matches!(
        kind,
        ProviderErrorKind::RateLimited
            | ProviderErrorKind::Timeout
            | ProviderErrorKind::Unavailable
    );
    ProviderErrorInfo {
        kind,
        message: crate::provider::metadata::provider_http_error(status, body),
        retryable,
        billing,
        trigger,
        http_status: Some(status),
        retry_after_seconds: header_retry_after(headers),
    }
}

fn classify_http(
    status: u16,
    lower: &str,
    billing: bool,
    context: bool,
    vision: bool,
    model: bool,
) -> ProviderErrorKind {
    if status == 401 {
        return ProviderErrorKind::KeyRefused;
    }
    if billing {
        return ProviderErrorKind::PlanUsageLimit;
    }
    if status == 403 {
        return if lower.contains("not allowed") || lower.contains("prohibited") {
            ProviderErrorKind::RouteProhibited
        } else {
            ProviderErrorKind::KeyRefused
        };
    }
    if model {
        return ProviderErrorKind::ModelUnavailable;
    }
    if status == 413 {
        return ProviderErrorKind::RequestTooLarge;
    }
    if status == 409 {
        return ProviderErrorKind::Conflict;
    }
    if vision && matches!(status, 400 | 404 | 422) {
        return ProviderErrorKind::VisionNotSupported;
    }
    if context {
        return ProviderErrorKind::ContextLength;
    }
    match status {
        408 => ProviderErrorKind::Timeout,
        429 => ProviderErrorKind::RateLimited,
        500.. => ProviderErrorKind::Unavailable,
        404 if unavailable_body(lower) => ProviderErrorKind::Unavailable,
        404 => ProviderErrorKind::NotFound,
        400 | 422 => ProviderErrorKind::InvalidRequest,
        _ => ProviderErrorKind::Unknown,
    }
}

fn fallback_trigger(
    status: u16,
    lower: &str,
    billing: bool,
    context: bool,
) -> Option<FallbackTrigger> {
    if status == 429 && !billing {
        Some(FallbackTrigger::RateLimit)
    } else if status >= 500 || status == 408 || (status == 404 && unavailable_body(lower)) {
        Some(FallbackTrigger::Outage)
    } else if context {
        Some(FallbackTrigger::ContextError)
    } else {
        None
    }
}

/// Normalize a transport-level failure (DNS, connect, timeout, reset).
pub fn normalize_transport_error(error: &str) -> ProviderErrorInfo {
    let lower = error.to_ascii_lowercase();
    let timed_out = lower.contains("timed out") || lower.contains("timeout");
    ProviderErrorInfo {
        kind: if timed_out {
            ProviderErrorKind::Timeout
        } else {
            ProviderErrorKind::Unavailable
        },
        message: format!("provider transport failed: {error}"),
        retryable: true,
        billing: false,
        trigger: Some(FallbackTrigger::Outage),
        http_status: None,
        retry_after_seconds: None,
    }
}

fn billing_error(status: u16, lower: &str) -> bool {
    if status == 402 {
        return true;
    }
    if !matches!(status, 400 | 403 | 422 | 429) {
        return false;
    }
    [
        "insufficient",
        "quota",
        "billing",
        "credit",
        "balance",
        "payment",
        "spend limit",
        "budget exceeded",
        "allowance",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn context_error(lower: &str) -> bool {
    [
        "context length",
        "context_length",
        "maximum context",
        "too many tokens",
        "too long",
        "prompt is too long",
        "context window",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn unavailable_body(lower: &str) -> bool {
    lower.contains("no endpoints")
        || lower.contains("no allowed providers")
        || lower.contains("unavailable")
}

fn model_unavailable_body(status: u16, lower: &str) -> bool {
    if !matches!(status, 400 | 404 | 410 | 422) {
        return false;
    }
    let model_word = lower.contains("model");
    model_word
        && [
            "not found",
            "no such model",
            "does not exist",
            "unknown model",
            "deprecated",
            "decommissioned",
            "retired",
            "renamed",
            "no longer available",
            "not available",
            "invalid model",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
}
