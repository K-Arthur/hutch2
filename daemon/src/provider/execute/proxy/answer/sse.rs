//! SSE assembly for proxied provider responses. Streaming tool-call
//! fragments concatenate by index; empty name fragments never overwrite an
//! accumulated name, and arguments are validated through the silent-failure
//! detector before the response is treated as a success.

use std::collections::BTreeMap;

use crate::json::{self, Json};
use crate::provider::deepseek::ToolCallInfo;
use crate::provider::request::ProviderAnswer;
use crate::provider::types::{ProviderInfo, ProviderKind};

use super::ProxyAnswer;

#[derive(Default)]
struct ToolCallBuilder {
    id: String,
    name: String,
    arguments: String,
}

impl ToolCallBuilder {
    fn merge(&mut self, item: &Json) {
        if let Some(id) = item.get("id").and_then(Json::as_str)
            && !id.is_empty()
            && self.id.is_empty()
        {
            self.id = id.to_string();
        }
        let Some(function) = item.get("function") else {
            return;
        };
        if let Some(name) = function.get("name").and_then(Json::as_str)
            && !name.is_empty()
        {
            self.name.push_str(name);
        }
        if let Some(arguments) = function.get("arguments").and_then(Json::as_str) {
            self.arguments.push_str(arguments);
        } else if let Some(arguments) = function.get("arguments")
            && !matches!(arguments, Json::Null)
        {
            self.arguments.push_str(&arguments.to_string());
        }
    }

    fn finish(self) -> ToolCallInfo {
        ToolCallInfo {
            id: self.id,
            name: self.name,
            arguments: self.arguments,
        }
    }
}

#[derive(Default)]
struct SseFields {
    id: Option<String>,
    model: String,
    endpoint: Option<String>,
    service_tier: Option<String>,
    usage: Option<Json>,
    finish_reason: Option<String>,
    content: String,
    reasoning: String,
    tool_calls: BTreeMap<u64, ToolCallBuilder>,
}

impl SseFields {
    fn tool_call_list(&self) -> Vec<ToolCallInfo> {
        self.tool_calls
            .values()
            .map(|builder| ToolCallBuilder {
                id: builder.id.clone(),
                name: builder.name.clone(),
                arguments: builder.arguments.clone(),
            })
            .map(ToolCallBuilder::finish)
            .collect()
    }
}

pub(super) fn parse_sse_answer(provider: &ProviderInfo, body: &str) -> Result<ProxyAnswer, String> {
    let fields = collect_sse_fields(body)?;
    let tool_calls = fields.tool_call_list();
    let usage_present = fields.usage.is_some();
    let usage = fields.usage.unwrap_or(Json::Null);
    let (cached_input_tokens, cache_read_source) = cache_read(&usage);
    let (cache_write_tokens, cache_write_source) = if provider.kind == ProviderKind::Anthropic {
        crate::provider::request::anthropic_cache_write(&usage)
    } else {
        (None, None)
    };
    let serving_endpoint = if provider.kind == ProviderKind::OpenRouter {
        fields.endpoint
    } else {
        Some(provider.api_base.clone())
    };
    Ok(ProxyAnswer {
        answer: ProviderAnswer {
            content: fields.content,
            reasoning: fields.reasoning,
            tool_calls,
            finish_reason: fields.finish_reason,
            model: fields.model,
            generation_id: fields.id,
            serving_endpoint,
            service_tier: fields.service_tier,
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
            cache_write_tokens,
            cache_write_source,
            provider_cost_usd: usage.get("cost").and_then(Json::as_f64),
        },
        usage_present,
    })
}

fn collect_sse_fields(body: &str) -> Result<SseFields, String> {
    let mut fields = SseFields::default();
    for line in body.lines() {
        let line = line.trim_start();
        let Some(payload) = line.strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        let chunk = json::parse(payload)
            .map_err(|error| format!("provider stream chunk is not JSON: {error}"))?;
        capture_sse_chunk(&mut fields, &chunk);
    }
    Ok(fields)
}

fn capture_sse_chunk(fields: &mut SseFields, chunk: &Json) {
    if let Some(value) = chunk.get("id").and_then(Json::as_str)
        && !value.is_empty()
        && fields.id.is_none()
    {
        fields.id = Some(value.to_string());
    }
    if let Some(value) = chunk.get("model").and_then(Json::as_str)
        && !value.is_empty()
    {
        fields.model = value.to_string();
    }
    if let Some(value) = chunk.get("provider").and_then(Json::as_str)
        && !value.is_empty()
    {
        fields.endpoint = Some(value.to_string());
    }
    if let Some(value) = chunk.get("service_tier").and_then(Json::as_str)
        && !value.is_empty()
    {
        fields.service_tier = Some(value.to_string());
    }
    if let Some(value) = chunk.get("usage")
        && value.as_object().is_some()
    {
        fields.usage = Some(value.clone());
    }
    if let Some(choices) = chunk.get("choices").and_then(Json::as_array) {
        capture_choices(fields, choices);
    }
}

fn capture_choices(fields: &mut SseFields, choices: &[Json]) {
    for choice in choices {
        if fields.finish_reason.is_none()
            && let Some(reason) = choice.get("finish_reason").and_then(Json::as_str)
        {
            fields.finish_reason = Some(reason.to_string());
        }
        let delta = choice.get("delta").or_else(|| choice.get("message"));
        let Some(delta) = delta else {
            continue;
        };
        append_string(&mut fields.content, delta.get("content"));
        append_reasoning(&mut fields.reasoning, delta);
        capture_tool_deltas(&mut fields.tool_calls, delta.get("tool_calls"));
    }
}

fn append_string(target: &mut String, value: Option<&Json>) {
    if let Some(text) = value.and_then(Json::as_str) {
        target.push_str(text);
    }
}

fn append_reasoning(target: &mut String, delta: &Json) {
    append_string(target, delta.get("reasoning_content"));
    append_string(target, delta.get("reasoning"));
}

fn capture_tool_deltas(tool_calls: &mut BTreeMap<u64, ToolCallBuilder>, value: Option<&Json>) {
    let Some(items) = value.and_then(Json::as_array) else {
        return;
    };
    for (position, item) in items.iter().enumerate() {
        let index = item
            .get("index")
            .and_then(Json::as_u64)
            .unwrap_or(position as u64);
        tool_calls.entry(index).or_default().merge(item);
    }
}

fn cache_read(usage: &Json) -> (Option<u64>, Option<&'static str>) {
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

#[cfg(test)]
#[path = "sse_tests.rs"]
mod tests;
