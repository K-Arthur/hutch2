use super::{
    ProviderErrorKind, RetryClass, RetryPolicy, normalize_http_error,
    normalize_http_error_with_headers, normalize_transport_error, parse_retry_after,
};
use crate::provider::request::FallbackTrigger;

#[test]
fn http_errors_normalize_to_stable_classes_and_triggers() {
    let auth = normalize_http_error(401, r#"{"error":{"message":"bad key"}}"#);
    assert_eq!(auth.kind, ProviderErrorKind::KeyRefused);
    assert!(!auth.retryable);
    assert_eq!(auth.trigger, None);

    let forbidden = normalize_http_error(403, r#"{"error":"route not allowed"}"#);
    assert_eq!(forbidden.kind, ProviderErrorKind::RouteProhibited);
    assert!(!forbidden.retryable);

    let billing = normalize_http_error(429, r#"{"error":"quota exceeded"}"#);
    assert_eq!(billing.kind, ProviderErrorKind::PlanUsageLimit);
    assert!(billing.billing);
    assert!(!billing.retryable);
    assert_eq!(billing.trigger, None);

    let rate = normalize_http_error(429, r#"{"error":"rate limit"}"#);
    assert_eq!(rate.kind, ProviderErrorKind::RateLimited);
    assert!(rate.retryable);
    assert_eq!(rate.trigger, Some(FallbackTrigger::RateLimit));

    let timeout = normalize_http_error(408, "timed out");
    assert_eq!(timeout.kind, ProviderErrorKind::Timeout);
    assert_eq!(timeout.trigger, Some(FallbackTrigger::Outage));

    let context = normalize_http_error(400, "maximum context length exceeded");
    assert_eq!(context.kind, ProviderErrorKind::ContextLength);
    assert_eq!(context.trigger, Some(FallbackTrigger::ContextError));

    let unavailable = normalize_http_error(503, "upstream unavailable");
    assert_eq!(unavailable.kind, ProviderErrorKind::Unavailable);
    assert!(unavailable.retryable);
    assert_eq!(unavailable.trigger, Some(FallbackTrigger::Outage));

    let missing = normalize_http_error(404, "model not found");
    assert_eq!(missing.kind, ProviderErrorKind::ModelUnavailable);
    assert!(!missing.retryable);
    let route_missing = normalize_http_error(404, "endpoint not found");
    assert_eq!(route_missing.kind, ProviderErrorKind::NotFound);

    let vision = normalize_http_error(400, "image input not supported");
    assert_eq!(vision.kind, ProviderErrorKind::VisionNotSupported);
    assert!(!vision.retryable);

    let transport = normalize_transport_error("connection timed out");
    assert_eq!(transport.kind, ProviderErrorKind::Timeout);
    assert!(transport.retryable);
    assert!(
        transport
            .to_json()
            .get("code")
            .and_then(crate::json::Json::as_str)
            .is_some()
    );
}

#[test]
fn handles_conflict_payload_too_large_and_retired_models() {
    let conflict = normalize_http_error(409, "conflict");
    assert_eq!(conflict.kind, ProviderErrorKind::Conflict);
    assert!(!conflict.retryable);
    assert_eq!(conflict.http_status, Some(409));

    let too_large = normalize_http_error(413, "request too large");
    assert_eq!(too_large.kind, ProviderErrorKind::RequestTooLarge);
    assert!(!too_large.retryable);

    let deprecated = normalize_http_error(404, r#"{"error":"model gpt-old is deprecated"}"#);
    assert_eq!(deprecated.kind, ProviderErrorKind::ModelUnavailable);
    assert_eq!(deprecated.trigger, None);
    assert!(!deprecated.retryable);

    let renamed = normalize_http_error(400, "model was renamed to new-model");
    assert_eq!(renamed.kind, ProviderErrorKind::ModelUnavailable);

    let unprocessable = normalize_http_error(422, "invalid parameter");
    assert_eq!(unprocessable.kind, ProviderErrorKind::InvalidRequest);
}

#[test]
fn retry_after_is_respected_and_generation_retries_are_conservative() {
    let headers = vec![("Retry-After".to_string(), "17".to_string())];
    let limited = normalize_http_error_with_headers(429, "rate limit", &headers);
    assert_eq!(limited.retry_after_seconds, Some(17));
    let policy = RetryPolicy::default();
    assert_eq!(policy.delay_ms_for(1, &limited), 17_000);
    assert!(policy.should_retry_class(&limited, 1, RetryClass::SafeIdempotent));
    assert!(policy.should_retry_class(&limited, 1, RetryClass::BillableGeneration));

    let outage = normalize_http_error(503, "upstream unavailable");
    assert!(policy.should_retry_class(&outage, 1, RetryClass::SafeIdempotent));
    assert!(!policy.should_retry_class(&outage, 1, RetryClass::BillableGeneration));
    let timeout = normalize_http_error(408, "timed out");
    assert!(!policy.should_retry_class(&timeout, 1, RetryClass::BillableGeneration));
    let quota = normalize_http_error(429, "quota exceeded");
    assert!(!policy.should_retry_class(&quota, 1, RetryClass::BillableGeneration));
    assert_eq!(parse_retry_after(" 42 "), Some(42));
    assert_eq!(parse_retry_after("not-a-date"), None);
    assert_eq!(parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"), Some(0));
}

#[test]
fn retry_policy_is_bounded_and_backs_off() {
    let policy = RetryPolicy::default();
    let retryable = normalize_http_error(503, "unavailable");
    let fatal = normalize_http_error(401, "bad key");
    assert!(policy.should_retry(&retryable, 1));
    assert!(policy.should_retry(&retryable, 2));
    assert!(!policy.should_retry(&retryable, 3));
    assert!(!policy.should_retry(&fatal, 1));
    assert_eq!(policy.delay_ms(1), 250);
    assert_eq!(policy.delay_ms(2), 500);
    assert_eq!(policy.delay_ms(100), 4_000);
}
