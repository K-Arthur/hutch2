use crate::json::{self, Json};

mod build;

pub use build::{build_request, http_error, send_attempt};

use super::deepseek::{self, ToolCallInfo};
use super::types::{ProviderInfo, ProviderKind};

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
    pub retry_after_seconds: Option<u64>,
}

impl AttemptError {
    pub fn other(message: impl Into<String>) -> Self {
        Self {
            trigger: None,
            billing: false,
            message: message.into(),
            retry_after_seconds: None,
        }
    }

    pub fn with_retry_after(mut self, error: &super::error::ProviderErrorInfo) -> Self {
        self.retry_after_seconds = error.retry_after_seconds;
        self
    }
}

pub fn parse_answer(provider: &ProviderInfo, body: &str) -> Result<ProviderAnswer, String> {
    use super::definition::ProviderProtocol;
    let value =
        json::parse(body).map_err(|error| format!("provider response is not JSON: {error}"))?;
    match super::definition::for_provider(provider).protocol {
        ProviderProtocol::AnthropicMessages
        | ProviderProtocol::AnthropicCompatible
        | ProviderProtocol::VertexAnthropic => parse_anthropic(provider, &value),
        ProviderProtocol::GeminiNative => super::gemini::parse_answer(provider, &value),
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
