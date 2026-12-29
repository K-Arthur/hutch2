use crate::json::Json;

use super::definition::ProviderProtocol;
use super::effort::{self, EffectiveEffort};
use super::multimodal;
use super::prompt::{CacheMechanism, PromptAssembly};
use super::routing::{EffectiveRouting, RunRequest};
use super::types::{ModelMetadata, ProviderInfo, ProviderKind};

#[allow(clippy::too_many_arguments)]
pub fn body(
    requested_model: &str,
    provider: &ProviderInfo,
    model: &ModelMetadata,
    request: &RunRequest,
    routing: &EffectiveRouting,
    assembly: &PromptAssembly,
    mechanism: CacheMechanism,
    max_tokens: u32,
    effort: Option<&EffectiveEffort>,
    protocol: ProviderProtocol,
) -> Json {
    match protocol {
        ProviderProtocol::AnthropicMessages
        | ProviderProtocol::AnthropicCompatible
        | ProviderProtocol::VertexAnthropic => anthropic_body(
            requested_model,
            request,
            assembly,
            mechanism,
            max_tokens,
            effort,
        ),
        _ if provider.kind == ProviderKind::OpenRouter => openrouter_body(
            requested_model,
            request,
            routing,
            assembly,
            max_tokens,
            effort,
        ),
        _ => chat_body(
            requested_model,
            provider,
            model,
            request,
            assembly,
            max_tokens,
            effort,
        ),
    }
}

fn chat_body(
    requested_model: &str,
    provider: &ProviderInfo,
    model: &ModelMetadata,
    request: &RunRequest,
    assembly: &PromptAssembly,
    max_tokens: u32,
    effort: Option<&EffectiveEffort>,
) -> Json {
    let mut entries = vec![
        ("model".to_string(), Json::string(requested_model)),
        ("messages".to_string(), messages(request, assembly)),
        ("max_tokens".to_string(), Json::from(max_tokens)),
    ];
    if provider.kind == ProviderKind::OpenAi && request.needs.structured_outputs {
        entries.push((
            "response_format".to_string(),
            Json::object(vec![("type", Json::string("json_object"))]),
        ));
    }
    effort::apply_to_entries(&mut entries, effort);
    let capabilities = super::registry::model_capabilities(provider, model);
    effort::apply_parallel_policy(&mut entries, &capabilities);
    Json::Object(entries)
}

fn openrouter_body(
    requested_model: &str,
    request: &RunRequest,
    routing: &EffectiveRouting,
    assembly: &PromptAssembly,
    max_tokens: u32,
    effort: Option<&EffectiveEffort>,
) -> Json {
    let mut entries = vec![
        ("model".to_string(), Json::string(requested_model)),
        ("messages".to_string(), messages(request, assembly)),
        ("max_tokens".to_string(), Json::from(max_tokens)),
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
    effort::apply_to_entries(&mut entries, effort);
    Json::Object(entries)
}

fn anthropic_body(
    requested_model: &str,
    request: &RunRequest,
    assembly: &PromptAssembly,
    mechanism: CacheMechanism,
    max_tokens: u32,
    effort: Option<&EffectiveEffort>,
) -> Json {
    let mut entries = vec![
        ("model".to_string(), Json::string(requested_model)),
        ("max_tokens".to_string(), Json::from(max_tokens)),
    ];
    if !assembly.prefix.is_empty() {
        entries.push((
            "system".to_string(),
            anthropic_system(&assembly.prefix, mechanism),
        ));
    }
    entries.push((
        "messages".to_string(),
        anthropic_messages(request, assembly),
    ));
    if let Some(EffectiveEffort {
        value: effort::ResolvedEffort::AnthropicBudget(budget),
        ..
    }) = effort
    {
        entries.push((
            "thinking".to_string(),
            Json::object(vec![
                ("type", Json::string("enabled")),
                ("budget_tokens", Json::from(*budget)),
            ]),
        ));
    }
    Json::Object(entries)
}

fn anthropic_system(prefix: &str, mechanism: CacheMechanism) -> Json {
    if mechanism == CacheMechanism::Explicit {
        Json::Array(vec![Json::object(vec![
            ("type", Json::string("text")),
            ("text", Json::string(prefix)),
            (
                "cache_control",
                Json::object(vec![("type", Json::string("ephemeral"))]),
            ),
        ])])
    } else {
        Json::string(prefix)
    }
}

fn messages(request: &RunRequest, assembly: &PromptAssembly) -> Json {
    let mut items = Vec::new();
    if !assembly.prefix.is_empty() {
        items.push(Json::object(vec![
            ("role", Json::string("system")),
            ("content", Json::string(&assembly.prefix)),
        ]));
    }
    items.push(Json::object(vec![
        ("role", Json::string("user")),
        (
            "content",
            multimodal::openai_user_content(&assembly.volatile, &request.attachments),
        ),
    ]));
    for result in &request.tool_results {
        items.push(result.openai_message());
    }
    Json::Array(items)
}

fn anthropic_messages(request: &RunRequest, assembly: &PromptAssembly) -> Json {
    let mut items = vec![Json::object(vec![
        ("role", Json::string("user")),
        (
            "content",
            multimodal::anthropic_user_content(&assembly.volatile, &request.attachments),
        ),
    ])];
    if !request.tool_results.is_empty() {
        items.push(Json::object(vec![
            ("role", Json::string("user")),
            (
                "content",
                Json::Array(
                    request
                        .tool_results
                        .iter()
                        .map(multimodal::ToolResultMessage::anthropic_block)
                        .collect(),
                ),
            ),
        ]));
    }
    Json::Array(items)
}
