use crate::json::{self, Json};
use crate::provider::effort::{self, CanonicalEffort, EffectiveEffort};
use crate::provider::multimodal;
use crate::provider::registry::ModelCapabilities;
use crate::provider::request::{self, ProviderAnswer};
use crate::provider::routing::{
    CapabilityNeeds, DEFAULT_MAX_OUTPUT_TOKENS, RouteDecision, RunRequest,
};
use crate::provider::types::{Difficulty, ProviderInfo, ProviderKind};

mod sse;

use sse::parse_sse_answer;

pub(super) struct ParsedProxyRequest {
    pub request: RunRequest,
    pub stream: bool,
}

pub(super) struct ProxyAnswer {
    pub answer: ProviderAnswer,
    pub usage_present: bool,
}

pub(super) fn parse_request(body: &Json, bot_id: &str) -> Result<ParsedProxyRequest, String> {
    body.as_object()
        .ok_or_else(|| "proxied request body must be a JSON object".to_string())?;
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .ok_or_else(|| "proxied request body has no messages array".to_string())?;
    let stream = body.get("stream").and_then(Json::as_bool).unwrap_or(false);
    let (system, volatile) = split_messages(messages);
    let mut request = RunRequest::new("");
    request.bot_id = bot_id.to_string();
    request.system = system;
    request.volatile_context = volatile;
    request.difficulty = Difficulty::Standard;
    request.needs = message_needs(body, messages)?;
    request.max_tokens = body
        .get("max_tokens")
        .and_then(Json::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(DEFAULT_MAX_OUTPUT_TOKENS);
    request.reasoning_effort = effort::explicit_from_body(body)?.map(CanonicalEffort::label);
    Ok(ParsedProxyRequest { request, stream })
}

fn message_needs(body: &Json, messages: &[Json]) -> Result<CapabilityNeeds, String> {
    let mut images = Vec::new();
    let mut tool_images = false;
    for message in messages {
        let role = message.get("role").and_then(Json::as_str).unwrap_or("");
        let found = multimodal::message_images(message)?;
        if !found.is_empty() && matches!(role, "tool" | "function") {
            tool_images = true;
        }
        images.extend(found);
    }
    let validated = multimodal::validate_image_batch(&images)?;
    Ok(CapabilityNeeds {
        tools: body
            .get("tools")
            .and_then(Json::as_array)
            .is_some_and(|items| !items.is_empty()),
        structured_outputs: body.get("response_format").is_some(),
        min_context: None,
        modality: (!validated.is_empty()).then(|| "image".to_string()),
        tool_images,
        streaming: false,
        persistent: false,
    })
}

fn split_messages(messages: &[Json]) -> (String, Vec<String>) {
    let split = messages
        .iter()
        .position(|message| message.get("role").and_then(Json::as_str) != Some("system"))
        .unwrap_or(messages.len());
    let system = messages[..split]
        .iter()
        .map(message_text)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let volatile = messages[split..]
        .iter()
        .map(|message| {
            let text = message_text(message);
            if text.is_empty() {
                message.to_string()
            } else {
                text
            }
        })
        .collect();
    (system, volatile)
}

fn message_text(message: &Json) -> String {
    match message.get("content") {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(|item| item.get("text").and_then(Json::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

pub(super) fn upstream_body(
    body: &Json,
    model: &str,
    decision: &RouteDecision,
    stream: bool,
    max_tokens: u32,
    effort: Option<&EffectiveEffort>,
    capabilities: &ModelCapabilities,
) -> Result<Json, String> {
    let Json::Object(mut entries) = body.clone() else {
        return Err("proxied request body must be a JSON object".to_string());
    };
    set_entry(&mut entries, "model", Json::string(model));
    set_entry(&mut entries, "max_tokens", Json::from(max_tokens));
    if decision.provider.provider.kind == ProviderKind::OpenRouter {
        set_entry(
            &mut entries,
            "usage",
            Json::object(vec![("include", Json::from(true))]),
        );
        set_entry(&mut entries, "provider", decision.routing.provider_object());
        if stream {
            ensure_stream_usage(&mut entries);
        }
    }
    effort::apply_to_entries(&mut entries, effort);
    effort::apply_parallel_policy(&mut entries, capabilities);
    Ok(Json::Object(entries))
}

fn ensure_stream_usage(entries: &mut Vec<(String, Json)>) {
    let mut options = match entries.iter().find(|(key, _)| key == "stream_options") {
        Some((_, Json::Object(existing))) => existing.clone(),
        _ => Vec::new(),
    };
    set_entry(&mut options, "include_usage", Json::from(true));
    set_entry(entries, "stream_options", Json::Object(options));
}

fn set_entry(entries: &mut Vec<(String, Json)>, key: &str, value: Json) {
    if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
        entry.1 = value;
    } else {
        entries.push((key.to_string(), value));
    }
}

pub(super) fn parse_answer(provider: &ProviderInfo, body: &str) -> Result<ProxyAnswer, String> {
    if body
        .lines()
        .any(|line| line.trim_start().starts_with("data:"))
    {
        parse_sse_answer(provider, body)
    } else {
        parse_json_answer(provider, body)
    }
}

fn parse_json_answer(provider: &ProviderInfo, body: &str) -> Result<ProxyAnswer, String> {
    let value =
        json::parse(body).map_err(|error| format!("provider response is not JSON: {error}"))?;
    let usage_present = value.get("usage").and_then(Json::as_object).is_some();
    let answer = request::parse_answer(provider, body)?;
    Ok(ProxyAnswer {
        answer,
        usage_present,
    })
}
