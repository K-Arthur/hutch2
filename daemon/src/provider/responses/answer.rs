use crate::json::Json;
use crate::provider::deepseek::ToolCallInfo;
use crate::provider::request::ProviderAnswer;
use crate::provider::types::ProviderInfo;

pub struct CompletedResponse {
    pub answer: ProviderAnswer,
    pub usage_present: bool,
}

pub fn from_response(
    response: &Json,
    provider: &ProviderInfo,
    trusted_completed: bool,
) -> Result<CompletedResponse, String> {
    if !trusted_completed {
        require_completed_status(response)?;
    }
    let (content, reasoning, tool_calls) = output_parts(response);
    let usage = response.get("usage").unwrap_or(&Json::Null);
    let usage_present = usage.as_object().is_some();
    let (cached_input_tokens, cache_read_source) = cached_tokens(usage);
    let finish_reason = if tool_calls.is_empty() {
        "stop"
    } else {
        "tool_calls"
    };
    Ok(CompletedResponse {
        answer: ProviderAnswer {
            content,
            reasoning,
            tool_calls,
            finish_reason: Some(finish_reason.to_string()),
            model: response
                .get("model")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            generation_id: response
                .get("id")
                .and_then(Json::as_str)
                .map(str::to_string),
            serving_endpoint: Some(provider.api_base.clone()),
            service_tier: response
                .get("service_tier")
                .and_then(Json::as_str)
                .map(str::to_string),
            input_tokens: usage
                .get("input_tokens")
                .and_then(Json::as_u64)
                .or_else(|| usage.get("prompt_tokens").and_then(Json::as_u64))
                .unwrap_or(0),
            output_tokens: usage
                .get("output_tokens")
                .and_then(Json::as_u64)
                .or_else(|| usage.get("completion_tokens").and_then(Json::as_u64))
                .unwrap_or(0),
            cached_input_tokens,
            cache_read_source,
            cache_write_tokens: None,
            cache_write_source: None,
            provider_cost_usd: None,
        },
        usage_present,
    })
}

fn output_parts(response: &Json) -> (String, String, Vec<ToolCallInfo>) {
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls = Vec::new();
    for item in response
        .get("output")
        .and_then(Json::as_array)
        .unwrap_or(&[])
    {
        match item.get("type").and_then(Json::as_str) {
            Some("message") => content.push_str(&message_text(item)),
            Some("reasoning") => reasoning.push_str(&reasoning_text(item)),
            Some("function_call") => tool_calls.push(function_call(item)),
            _ => {}
        }
    }
    (content, reasoning, tool_calls)
}

fn require_completed_status(response: &Json) -> Result<(), String> {
    match response.get("status").and_then(Json::as_str) {
        Some("completed") | None => Ok(()),
        Some("incomplete") => Err(incomplete_message(response)),
        Some("failed") => Err(failed_message(response)),
        Some(other) => Err(format!("responses API returned status {other}")),
    }
}

pub fn incomplete_message(response: &Json) -> String {
    let reason = response
        .get("incomplete_details")
        .and_then(|details| details.get("reason"))
        .and_then(Json::as_str)
        .unwrap_or("unknown");
    format!("response incomplete: {reason}")
}

pub fn failed_message(response: &Json) -> String {
    let message = response
        .get("error")
        .and_then(|error| {
            error
                .get("message")
                .and_then(Json::as_str)
                .or_else(|| error.as_str())
        })
        .or_else(|| response.get("message").and_then(Json::as_str))
        .unwrap_or("response failed without a provider message");
    format!("response failed: {message}")
}

fn message_text(item: &Json) -> String {
    item.get("content")
        .and_then(Json::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter(|part| {
                    matches!(
                        part.get("type").and_then(Json::as_str),
                        Some("output_text" | "text" | "input_text")
                    )
                })
                .filter_map(|part| part.get("text").and_then(Json::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

fn reasoning_text(item: &Json) -> String {
    item.get("summary")
        .and_then(Json::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Json::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

fn function_call(item: &Json) -> ToolCallInfo {
    let id = item
        .get("call_id")
        .and_then(Json::as_str)
        .or_else(|| item.get("id").and_then(Json::as_str))
        .unwrap_or("call")
        .to_string();
    let name = item
        .get("name")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    let arguments = match item.get("arguments") {
        Some(Json::String(text)) => text.clone(),
        Some(value) => value.to_string(),
        None => "{}".to_string(),
    };
    ToolCallInfo {
        id,
        name,
        arguments,
    }
}

fn cached_tokens(usage: &Json) -> (Option<u64>, Option<&'static str>) {
    if let Some(value) = usage
        .get("input_tokens_details")
        .and_then(|details| details.get("cached_tokens"))
        .and_then(Json::as_u64)
    {
        return (
            Some(value),
            Some("usage.input_tokens_details.cached_tokens"),
        );
    }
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
    (None, None)
}

pub fn chat_completion_json(answer: &ProviderAnswer) -> Json {
    let mut message = vec![
        ("role".to_string(), Json::string("assistant")),
        ("content".to_string(), Json::string(&answer.content)),
    ];
    if !answer.reasoning.is_empty() {
        message.push((
            "reasoning_content".to_string(),
            Json::string(&answer.reasoning),
        ));
    }
    if !answer.tool_calls.is_empty() {
        message.push((
            "tool_calls".to_string(),
            Json::Array(answer.tool_calls.iter().map(tool_call_json).collect()),
        ));
    }
    Json::object(vec![
        (
            "id",
            Json::string(answer.generation_id.as_deref().unwrap_or("")),
        ),
        ("object", Json::string("chat.completion")),
        ("model", Json::string(&answer.model)),
        (
            "choices",
            Json::Array(vec![Json::object(vec![
                ("index", Json::from(0)),
                ("message", Json::Object(message)),
                (
                    "finish_reason",
                    Json::string(answer.finish_reason.as_deref().unwrap_or("stop")),
                ),
            ])]),
        ),
        ("usage", usage_json(answer)),
    ])
}

fn tool_call_json(call: &ToolCallInfo) -> Json {
    Json::object(vec![
        ("id", Json::string(&call.id)),
        ("type", Json::string("function")),
        (
            "function",
            Json::object(vec![
                ("name", Json::string(&call.name)),
                ("arguments", Json::string(&call.arguments)),
            ]),
        ),
    ])
}

fn usage_json(answer: &ProviderAnswer) -> Json {
    let mut usage = vec![
        ("prompt_tokens".to_string(), Json::from(answer.input_tokens)),
        (
            "completion_tokens".to_string(),
            Json::from(answer.output_tokens),
        ),
        (
            "total_tokens".to_string(),
            Json::from(answer.input_tokens.saturating_add(answer.output_tokens)),
        ),
    ];
    if let Some(cached) = answer.cached_input_tokens {
        usage.push((
            "prompt_tokens_details".to_string(),
            Json::object(vec![("cached_tokens", Json::from(cached))]),
        ));
    }
    Json::Object(usage)
}

pub fn content_chunk(id: &str, model: &str, text: &str) -> String {
    delta_chunk(
        id,
        model,
        Json::object(vec![("content", Json::string(text))]),
    )
}

pub fn reasoning_chunk(id: &str, model: &str, text: &str) -> String {
    delta_chunk(
        id,
        model,
        Json::object(vec![("reasoning_content", Json::string(text))]),
    )
}

fn delta_chunk(id: &str, model: &str, delta: Json) -> String {
    let chunk = Json::object(vec![
        ("id", Json::string(id)),
        ("object", Json::string("chat.completion.chunk")),
        ("model", Json::string(model)),
        (
            "choices",
            Json::Array(vec![Json::object(vec![
                ("index", Json::from(0)),
                ("delta", delta),
                ("finish_reason", Json::Null),
            ])]),
        ),
    ]);
    format!("data: {chunk}\n\n")
}

pub fn tool_calls_chunk(id: &str, model: &str, answer: &ProviderAnswer) -> String {
    let calls: Vec<Json> = answer
        .tool_calls
        .iter()
        .enumerate()
        .map(|(index, call)| {
            Json::object(vec![
                ("index", Json::from(index as u64)),
                ("id", Json::string(&call.id)),
                ("type", Json::string("function")),
                (
                    "function",
                    Json::object(vec![
                        ("name", Json::string(&call.name)),
                        ("arguments", Json::string(&call.arguments)),
                    ]),
                ),
            ])
        })
        .collect();
    delta_chunk(
        id,
        model,
        Json::object(vec![("tool_calls", Json::Array(calls))]),
    )
}

pub fn finish_chunk(id: &str, model: &str, finish_reason: &str) -> String {
    let chunk = Json::object(vec![
        ("id", Json::string(id)),
        ("object", Json::string("chat.completion.chunk")),
        ("model", Json::string(model)),
        (
            "choices",
            Json::Array(vec![Json::object(vec![
                ("index", Json::from(0)),
                ("delta", Json::object(vec![])),
                ("finish_reason", Json::string(finish_reason)),
            ])]),
        ),
    ]);
    format!("data: {chunk}\n\n")
}

pub fn usage_chunk(id: &str, model: &str, answer: &ProviderAnswer) -> String {
    let chunk = Json::object(vec![
        ("id", Json::string(id)),
        ("object", Json::string("chat.completion.chunk")),
        ("model", Json::string(model)),
        ("choices", Json::Array(vec![])),
        ("usage", usage_json(answer)),
    ]);
    format!("data: {chunk}\n\n")
}

pub const DONE: &str = "data: [DONE]\n\n";
