use super::*;
use crate::provider::types::*;

fn provider(kind: ProviderKind) -> ProviderInfo {
    ProviderInfo {
        id: "p".to_string(),
        kind,
        display_name: "P".to_string(),
        api_base: "https://example.test/v1".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:P".to_string(),
        },
    }
}

#[test]
fn classifies_rate_limits_and_context_errors() {
    assert_eq!(
        http_error(429, "{}").trigger,
        Some(FallbackTrigger::RateLimit)
    );
    assert_eq!(http_error(503, "{}").trigger, Some(FallbackTrigger::Outage));
    assert_eq!(
        http_error(
            400,
            r#"{"error":{"message":"maximum context length exceeded"}}"#
        )
        .trigger,
        Some(FallbackTrigger::ContextError)
    );
    assert_eq!(http_error(401, "{}").trigger, None);
}

#[test]
fn classifies_billing_refusals_without_treating_context_errors_as_billing() {
    assert!(http_error(402, "{}").billing);
    assert!(
        http_error(
            400,
            r#"{"error":{"message":"insufficient credit balance"}}"#
        )
        .billing
    );
    assert!(
        !http_error(
            400,
            r#"{"error":{"message":"maximum context length exceeded"}}"#
        )
        .billing
    );
    assert!(!http_error(401, "{}").billing);
}

#[test]
fn parses_openrouter_answer_metadata() {
    let answer = parse_answer(
        &provider(ProviderKind::OpenRouter),
        r#"{"id":"gen-1","model":"vendor/model","provider":"Relace","choices":[{"message":{"content":"PING"}}],"usage":{"prompt_tokens":10,"completion_tokens":2,"cost":0.000001,"prompt_tokens_details":{"cached_tokens":1}}}"#,
    )
    .expect("answer");
    assert_eq!(answer.content, "PING");
    assert_eq!(answer.generation_id.as_deref(), Some("gen-1"));
    assert_eq!(answer.serving_endpoint.as_deref(), Some("Relace"));
    assert_eq!(answer.input_tokens, 10);
    assert_eq!(answer.cached_input_tokens, Some(1));
    assert_eq!(
        answer.cache_read_source,
        Some("usage.prompt_tokens_details.cached_tokens")
    );
    assert_eq!(answer.provider_cost_usd, Some(0.000001));
}

#[test]
fn parses_anthropic_answer_metadata() {
    let answer = parse_answer(
        &provider(ProviderKind::Anthropic),
        r#"{"id":"msg-1","model":"claude","content":[{"type":"text","text":"PING"}],"usage":{"input_tokens":9,"output_tokens":1,"cache_read_input_tokens":2,"cache_creation_input_tokens":3}}"#,
    )
    .expect("answer");
    assert_eq!(answer.content, "PING");
    assert_eq!(answer.input_tokens, 14);
    assert_eq!(answer.cached_input_tokens, Some(2));
    assert_eq!(
        answer.cache_read_source,
        Some("usage.cache_read_input_tokens")
    );
    assert_eq!(answer.cache_write_tokens, Some(3));
    assert_eq!(
        answer.cache_write_source,
        Some("usage.cache_creation_input_tokens")
    );
}

#[test]
fn absent_cache_fields_are_unavailable_not_zero() {
    let chat = parse_answer(
        &provider(ProviderKind::OpenAi),
        r#"{"id":"chat-1","model":"gpt","choices":[{"message":{"content":"PING"}}],"usage":{"prompt_tokens":9,"completion_tokens":1}}"#,
    )
    .expect("answer");
    assert_eq!(chat.cached_input_tokens, None);
    assert_eq!(chat.cache_read_source, None);
    let anthropic = parse_answer(
        &provider(ProviderKind::Anthropic),
        r#"{"id":"msg-1","model":"claude","content":[{"type":"text","text":"PING"}],"usage":{"input_tokens":9,"output_tokens":1}}"#,
    )
    .expect("answer");
    assert_eq!(anthropic.cached_input_tokens, None);
    assert_eq!(anthropic.cache_read_source, None);
    assert_eq!(anthropic.cache_write_tokens, None);
    assert_eq!(anthropic.cache_write_source, None);
}
