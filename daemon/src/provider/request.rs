use crate::json::{self, Json};

use super::deepseek::{self, ToolCallInfo};
use super::effort;
use super::metadata::{auth_headers, billing_error, provider_http_error};
use super::multimodal;
use super::pricing;
use super::prompt::{self, PromptAssembly};
use super::request_body;
use super::routing::{EffectiveRouting, RunRequest, output_ceiling};
use super::types::{ModelMetadata, ProviderInfo, ProviderKind};

#[derive(Clone, Debug)]
pub struct ProviderAnswer {
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCallInfo>,
    pub finish_reason: Option<String>,
    pub model: String,
    pub generation_id: Option<String>,
    pub serving_endpoint: Option<String>,
    pub service_tier: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: Option<u64>,
    pub cache_read_source: Option<&'static str>,
    pub cache_write_tokens: Option<u64>,
    pub cache_write_source: Option<&'static str>,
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
    pub billing: bool,
    pub message: String,
}

impl AttemptError {
    pub fn other(message: impl Into<String>) -> Self {
        Self {
            trigger: None,
            billing: false,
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
    secret: Option<&str>,
    assembly: &PromptAssembly,
) -> Result<super::http::HttpRequest, String> {
    multimodal::validate_request_blocks(request)?;
    let model_id = pricing::request_model(&model.id, variant);
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    headers.extend(auth_headers(provider, secret));
    let mechanism = prompt::cache_mechanism(provider.kind, model);
    let mut max_tokens = output_ceiling(request.max_tokens, model.max_output_tokens);
    let effective = effort::resolve_effort(provider, model, request)?;
    if deepseek::is_deepseek_route(&provider.id, &model.id) {
        max_tokens = effective.as_ref().map_or(max_tokens, |value| {
            deepseek::output_ceiling(
                max_tokens,
                model.max_output_tokens,
                value.value.headroom_tier(),
            )
        });
    }
    max_tokens = effort::output_tokens_for(model, max_tokens, effective.as_ref())?;
    let body = request_body::body(
        &model_id,
        provider,
        model,
        request,
        routing,
        assembly,
        mechanism,
        max_tokens,
        effective.as_ref(),
    );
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

pub fn send_attempt(
    transport: &dyn super::http::HttpTransport,
    request: &super::http::HttpRequest,
    provider: &ProviderInfo,
) -> Result<ProviderAnswer, AttemptError> {
    let response = transport.send(request).map_err(|error| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        billing: false,
        message: error,
    })?;
    if !(200..300).contains(&response.status) {
        return Err(http_error(response.status, &response.body));
    }
    parse_answer(provider, &response.body).map_err(|error| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        billing: false,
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
    let billing = billing_error(status, &lower);
    AttemptError {
        trigger,
        billing,
        message,
    }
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
    let (cache_read, cache_read_source) = anthropic_cache_read(usage);
    let (cache_write, cache_write_source) = anthropic_cache_write(usage);
    let input_tokens = usage
        .get("input_tokens")
        .and_then(Json::as_u64)
        .unwrap_or(0)
        .saturating_add(cache_read.unwrap_or(0))
        .saturating_add(cache_write.unwrap_or(0));
    Ok(ProviderAnswer {
        content,
        reasoning: deepseek::parse_anthropic_reasoning(value.get("content").unwrap_or(&Json::Null)),
        tool_calls: deepseek::parse_anthropic_tools(value.get("content").unwrap_or(&Json::Null)),
        finish_reason: value
            .get("stop_reason")
            .and_then(Json::as_str)
            .map(str::to_string),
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
        cache_read_source,
        cache_write_tokens: cache_write,
        cache_write_source,
        provider_cost_usd: None,
    })
}

fn anthropic_cache_read(usage: &Json) -> (Option<u64>, Option<&'static str>) {
    match usage.get("cache_read_input_tokens").and_then(Json::as_u64) {
        Some(value) => (Some(value), Some("usage.cache_read_input_tokens")),
        None => (None, None),
    }
}

pub(crate) fn anthropic_cache_write(usage: &Json) -> (Option<u64>, Option<&'static str>) {
    match usage
        .get("cache_creation_input_tokens")
        .and_then(Json::as_u64)
    {
        Some(value) => (Some(value), Some("usage.cache_creation_input_tokens")),
        None => (None, None),
    }
}

fn chat_cache_read(usage: &Json) -> (Option<u64>, Option<&'static str>) {
    if let Some(value) = usage
        .get("prompt_tokens_details")
        .and_then(|details| details.get("cached_tokens"))
        .and_then(Json::as_u64)
    {
        return (
            Some(value),
            Some("usage.prompt_tokens_details.cached_tokens"),
        );
    }
    if let Some(value) = usage.get("prompt_cache_hit_tokens").and_then(Json::as_u64) {
        return (Some(value), Some("usage.prompt_cache_hit_tokens"));
    }
    (None, None)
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
    let (cached_input_tokens, cache_read_source) = chat_cache_read(usage);
    Ok(ProviderAnswer {
        content: message_content(message),
        reasoning: deepseek::parse_reasoning(message),
        tool_calls: deepseek::parse_tool_calls(message),
        finish_reason: deepseek::parse_finish_reason(choice),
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
        cached_input_tokens,
        cache_read_source,
        cache_write_tokens: None,
        cache_write_source: None,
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
#[path = "request_tests.rs"]
mod tests;
