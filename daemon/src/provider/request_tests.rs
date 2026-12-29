use super::*;
use crate::provider::prompt::PromptAssembly;
use crate::provider::routing::{EffectiveRouting, RunRequest};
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
        ..Default::default()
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

fn test_model(id: &str) -> ModelMetadata {
    ModelMetadata {
        id: id.to_string(),
        display_name: id.to_string(),
        metadata_source: "live".to_string(),
        context_length: 128_000,
        max_output_tokens: 4_096,
        modalities: vec!["text".to_string()],
        ..Default::default()
    }
}

fn routing() -> EffectiveRouting {
    EffectiveRouting {
        order: Vec::new(),
        only: Vec::new(),
        ignore: Vec::new(),
        sort: "price".to_string(),
        max_price: MaxPrice {
            prompt: None,
            completion: None,
            request: None,
        },
        allow_fallbacks: false,
        zdr_flag: None,
        quantizations: None,
    }
}

fn assembly() -> PromptAssembly {
    PromptAssembly {
        prefix: "system".to_string(),
        volatile: "hello".to_string(),
        stable_layers: Vec::new(),
    }
}

#[test]
fn gemini_native_builds_native_endpoint_and_header() {
    let provider = ProviderInfo {
        id: "google".to_string(),
        kind: ProviderKind::Other,
        display_name: "Google Gemini".to_string(),
        api_base: "https://generativelanguage.googleapis.com/v1beta".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:GEMINI_API_KEY".to_string(),
        },
        ..Default::default()
    };
    let model = test_model("gemini-2.5-pro");
    let request = RunRequest::new("hello");
    let built = build_request(
        &provider,
        &model,
        &request,
        None,
        &routing(),
        Some("gem-key"),
        &assembly(),
    )
    .expect("request");
    assert_eq!(
        built.url,
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
    );
    assert!(
        built
            .headers
            .contains(&("x-goog-api-key".to_string(), "gem-key".to_string()))
    );
    assert!(
        !built
            .headers
            .iter()
            .any(|(name, _)| name == "Authorization")
    );
    let body = built.body.expect("body");
    assert!(body.contains("\"contents\""));
    assert!(!body.contains("\"messages\""));
}

#[test]
fn anthropic_compatible_uses_messages_wire_with_api_key_header() {
    let provider = ProviderInfo {
        id: "synthetic".to_string(),
        kind: ProviderKind::Other,
        display_name: "Synthetic".to_string(),
        api_base: "https://api.synthetic.new/anthropic/v1".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:SYNTHETIC_API_KEY".to_string(),
        },
        ..Default::default()
    };
    let model = test_model("claude-sonnet-4-5");
    let request = RunRequest::new("hello");
    let built = build_request(
        &provider,
        &model,
        &request,
        None,
        &routing(),
        Some("syn-key"),
        &assembly(),
    )
    .expect("request");
    assert_eq!(built.url, "https://api.synthetic.new/anthropic/v1/messages");
    assert!(
        built
            .headers
            .contains(&("x-api-key".to_string(), "syn-key".to_string()))
    );
    assert!(
        built
            .headers
            .iter()
            .any(|(name, _)| name == "anthropic-version")
    );
    let body = built.body.expect("body");
    assert!(body.contains("\"max_tokens\""));
    assert!(body.contains("\"role\":\"user\""));
}

struct RetryAfterTransport;

impl crate::provider::HttpTransport for RetryAfterTransport {
    fn send(
        &self,
        _request: &crate::provider::HttpRequest,
    ) -> Result<crate::provider::HttpResponse, String> {
        unreachable!("send_with_headers must be used")
    }

    fn send_with_headers(
        &self,
        _request: &crate::provider::HttpRequest,
    ) -> Result<(crate::provider::HttpResponse, Vec<(String, String)>), String> {
        Ok((
            crate::provider::HttpResponse {
                status: 429,
                body: r#"{"error":"rate limit"}"#.to_string(),
            },
            vec![("Retry-After".to_string(), "3".to_string())],
        ))
    }
}

#[test]
fn send_attempt_surfaces_retry_after_without_leaking_the_key() {
    let provider = ProviderInfo {
        id: "openai".to_string(),
        kind: ProviderKind::OpenAi,
        display_name: "OpenAI".to_string(),
        api_base: "https://api.openai.com/v1".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:OPENAI_API_KEY".to_string(),
        },
        ..Default::default()
    };
    let request = crate::provider::HttpRequest {
        method: "POST".to_string(),
        url: "https://api.openai.com/v1/chat/completions".to_string(),
        headers: vec![("Authorization".to_string(), "Bearer sk-secret".to_string())],
        body: Some("{}".to_string()),
    };
    let error = send_attempt(&RetryAfterTransport, &request, &provider).expect_err("429");
    assert_eq!(error.trigger, Some(FallbackTrigger::RateLimit));
    assert_eq!(error.retry_after_seconds, Some(3));
    assert!(!error.message.contains("sk-secret"));
}
