use crate::json::{self, Json};

use super::metadata::{auth_headers, provider_http_error};
use super::pricing;
use super::routing::{EffectiveRouting, RunRequest};
use super::types::{ModelMetadata, ProviderInfo, ProviderKind};

#[derive(Clone, Debug)]
pub struct ProviderAnswer {
    pub content: String,
    pub model: String,
    pub generation_id: Option<String>,
    pub serving_endpoint: Option<String>,
    pub service_tier: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
    pub provider_cost_usd: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackTrigger {
    Outage,
    RateLimit,
    ContextError,
}

impl FallbackTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outage => "outage",
            Self::RateLimit => "rate_limit",
            Self::ContextError => "context_error",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AttemptError {
    pub trigger: Option<FallbackTrigger>,
    pub message: String,
}

impl AttemptError {
    pub fn other(message: impl Into<String>) -> Self {
        Self {
            trigger: None,
            message: message.into(),
        }
    }
}

pub fn build_request(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    request: &RunRequest,
    variant: Option<&str>,
    routing: &EffectiveRouting,
    _zdr: bool,
    secret: Option<&str>,
) -> Result<super::http::HttpRequest, String> {
    let model_id = pricing::request_model(&model.id, variant);
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    headers.extend(auth_headers(provider, secret));
    let body = match provider.kind {
        ProviderKind::Anthropic => anthropic_body(&model_id, request),
        ProviderKind::OpenRouter => openrouter_body(&model_id, request, routing),
        _ => chat_body(&model_id, request, provider.kind),
    };
    let path = match provider.kind {
        ProviderKind::Anthropic => "messages",
        _ => "chat/completions",
    };
    Ok(super::http::HttpRequest {
        method: "POST".to_string(),
        url: super::metadata::join_url(&provider.api_base, path),
        headers,
        body: Some(body.to_string()),
    })
}

fn chat_body(model: &str, request: &RunRequest, kind: ProviderKind) -> Json {
    let mut entries = vec![
        ("model".to_string(), Json::string(model)),
        ("messages".to_string(), messages(&request.prompt)),
        ("max_tokens".to_string(), Json::from(request.max_tokens)),
    ];
    if kind == ProviderKind::OpenAi && request.needs.structured_outputs {
        entries.push((
            "response_format".to_string(),
            Json::object(vec![("type", Json::string("json_object"))]),
        ));
    }
    Json::Object(entries)
}

fn openrouter_body(model: &str, request: &RunRequest, routing: &EffectiveRouting) -> Json {
    let mut entries = vec![
        ("model".to_string(), Json::string(model)),
        ("messages".to_string(), messages(&request.prompt)),
        ("max_tokens".to_string(), Json::from(request.max_tokens)),
        (
            "usage".to_string(),
            Json::object(vec![("include", Json::from(true))]),
        ),
        ("provider".to_string(), routing.provider_object()),
    ];
    if request.needs.structured_outputs {
        entries.push((
            "response_format".to_string(),
            Json::object(vec![("type", Json::string("json_object"))]),
        ));
    }
    if let Some(effort) = &request.reasoning_effort {
        entries.push((
            "reasoning".to_string(),
            Json::object(vec![("effort", Json::string(effort))]),
        ));
    }
    Json::Object(entries)
}

fn anthropic_body(model: &str, request: &RunRequest) -> Json {
    Json::object(vec![
        ("model", Json::string(model)),
        ("max_tokens", Json::from(request.max_tokens)),
        ("messages", messages(&request.prompt)),
    ])
}

fn messages(prompt: &str) -> Json {
    Json::Array(vec![Json::object(vec![
        ("role", Json::string("user")),
        ("content", Json::string(prompt)),
    ])])
}

pub fn send_attempt(
    transport: &dyn super::http::HttpTransport,
    request: &super::http::HttpRequest,
    provider: &ProviderInfo,
) -> Result<ProviderAnswer, AttemptError> {
    let response = transport.send(request).map_err(|error| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        message: error,
    })?;
    if !(200..300).contains(&response.status) {
        return Err(http_error(response.status, &response.body));
    }
    parse_answer(provider, &response.body).map_err(|error| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        message: error,
    })
}

pub fn http_error(status: u16, body: &str) -> AttemptError {
    let message = provider_http_error(status, body);
    let lower = body.to_ascii_lowercase();
    let trigger = if status == 429 {
        Some(FallbackTrigger::RateLimit)
    } else if status >= 500
        || status == 408
        || (status == 404
            && (lower.contains("no endpoints")
                || lower.contains("no allowed providers")
                || lower.contains("unavailable")))
    {
        Some(FallbackTrigger::Outage)
    } else if (status == 400 || status == 422) && context_error(&lower) {
        Some(FallbackTrigger::ContextError)
    } else {
        None
    };
    AttemptError { trigger, message }
}

fn context_error(body: &str) -> bool {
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
    .any(|marker| body.contains(marker))
}

pub fn parse_answer(provider: &ProviderInfo, body: &str) -> Result<ProviderAnswer, String> {
    let value =
        json::parse(body).map_err(|error| format!("provider response is not JSON: {error}"))?;
    match provider.kind {
        ProviderKind::Anthropic => parse_anthropic(provider, &value),
        _ => parse_chat(provider, &value),
    }
}

fn parse_anthropic(provider: &ProviderInfo, value: &Json) -> Result<ProviderAnswer, String> {
    let content = value
        .get("content")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Json::as_str))
                .collect::<String>()
        })
        .unwrap_or_default();
    let usage = value.get("usage").unwrap_or(&Json::Null);
    let cache_read = usage
        .get("cache_read_input_tokens")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let input_tokens = usage
        .get("input_tokens")
        .and_then(Json::as_u64)
        .unwrap_or(0)
        .saturating_add(cache_read);
    Ok(ProviderAnswer {
        content,
        model: value
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        generation_id: value.get("id").and_then(Json::as_str).map(str::to_string),
        serving_endpoint: Some(provider.api_base.clone()),
        service_tier: None,
        input_tokens,
        output_tokens: usage
            .get("output_tokens")
            .and_then(Json::as_u64)
            .unwrap_or(0),
        cached_input_tokens: cache_read,
        provider_cost_usd: None,
    })
}

fn parse_chat(provider: &ProviderInfo, value: &Json) -> Result<ProviderAnswer, String> {
    let choice = value
        .get("choices")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .ok_or_else(|| "provider response has no choices".to_string())?;
    let message = choice.get("message").unwrap_or(&Json::Null);
    let usage = value.get("usage").unwrap_or(&Json::Null);
    let serving_endpoint = if provider.kind == ProviderKind::OpenRouter {
        value
            .get("provider")
            .and_then(Json::as_str)
            .map(str::to_string)
    } else {
        Some(provider.api_base.clone())
    };
    Ok(ProviderAnswer {
        content: message_content(message),
        model: value
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        generation_id: value.get("id").and_then(Json::as_str).map(str::to_string),
        serving_endpoint,
        service_tier: value
            .get("service_tier")
            .and_then(Json::as_str)
            .map(str::to_string),
        input_tokens: usage
            .get("prompt_tokens")
            .and_then(Json::as_u64)
            .or_else(|| usage.get("input_tokens").and_then(Json::as_u64))
            .unwrap_or(0),
        output_tokens: usage
            .get("completion_tokens")
            .and_then(Json::as_u64)
            .or_else(|| usage.get("output_tokens").and_then(Json::as_u64))
            .unwrap_or(0),
        cached_input_tokens: usage
            .get("prompt_tokens_details")
            .and_then(|details| details.get("cached_tokens"))
            .and_then(Json::as_u64)
            .unwrap_or(0),
        provider_cost_usd: usage.get("cost").and_then(Json::as_f64),
    })
}

fn message_content(message: &Json) -> String {
    if let Some(text) = message.get("content").and_then(Json::as_str) {
        return text.to_string();
    }
    message
        .get("content")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Json::as_str))
                .collect::<String>()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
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
        assert_eq!(answer.cached_input_tokens, 1);
        assert_eq!(answer.provider_cost_usd, Some(0.000001));
    }

    #[test]
    fn parses_anthropic_answer_metadata() {
        let answer = parse_answer(
            &provider(ProviderKind::Anthropic),
            r#"{"id":"msg-1","model":"claude","content":[{"type":"text","text":"PING"}],"usage":{"input_tokens":9,"output_tokens":1,"cache_read_input_tokens":2}}"#,
        )
        .expect("answer");
        assert_eq!(answer.content, "PING");
        assert_eq!(answer.input_tokens, 11);
        assert_eq!(answer.cached_input_tokens, 2);
    }
}
