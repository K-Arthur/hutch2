use crate::json::Json;

use super::prompt::{CacheMechanism, PromptAssembly};
use super::routing::{EffectiveRouting, RunRequest};
use super::types::ProviderKind;

#[allow(clippy::too_many_arguments)]
pub fn body(
    kind: ProviderKind,
    model: &str,
    request: &RunRequest,
    routing: &EffectiveRouting,
    assembly: &PromptAssembly,
    mechanism: CacheMechanism,
    max_tokens: u32,
    effort: Option<&str>,
) -> Json {
    match kind {
        ProviderKind::Anthropic => anthropic_body(model, request, assembly, mechanism, max_tokens),
        ProviderKind::OpenRouter => {
            openrouter_body(model, request, routing, assembly, max_tokens, effort)
        }
        _ => chat_body(model, request, kind, assembly, max_tokens, effort),
    }
}

fn chat_body(
    model: &str,
    request: &RunRequest,
    kind: ProviderKind,
    assembly: &PromptAssembly,
    max_tokens: u32,
    effort: Option<&str>,
) -> Json {
    let mut entries = vec![
        ("model".to_string(), Json::string(model)),
        ("messages".to_string(), messages(assembly)),
        ("max_tokens".to_string(), Json::from(max_tokens)),
    ];
    if kind == ProviderKind::OpenAi && request.needs.structured_outputs {
        entries.push((
            "response_format".to_string(),
            Json::object(vec![("type", Json::string("json_object"))]),
        ));
    }
    if let Some(effort) = effort {
        entries.push((
            "reasoning".to_string(),
            Json::object(vec![("effort", Json::string(effort))]),
        ));
    }
    Json::Object(entries)
}

fn openrouter_body(
    model: &str,
    request: &RunRequest,
    routing: &EffectiveRouting,
    assembly: &PromptAssembly,
    max_tokens: u32,
    effort: Option<&str>,
) -> Json {
    let mut entries = vec![
        ("model".to_string(), Json::string(model)),
        ("messages".to_string(), messages(assembly)),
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
    if let Some(effort) = effort {
        entries.push((
            "reasoning".to_string(),
            Json::object(vec![("effort", Json::string(effort))]),
        ));
    }
    Json::Object(entries)
}

fn anthropic_body(
    model: &str,
    _request: &RunRequest,
    assembly: &PromptAssembly,
    mechanism: CacheMechanism,
    max_tokens: u32,
) -> Json {
    let mut entries = vec![
        ("model".to_string(), Json::string(model)),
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
        Json::Array(vec![user_message(&assembly.volatile)]),
    ));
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

fn messages(assembly: &PromptAssembly) -> Json {
    let mut items = Vec::new();
    if !assembly.prefix.is_empty() {
        items.push(Json::object(vec![
            ("role", Json::string("system")),
            ("content", Json::string(&assembly.prefix)),
        ]));
    }
    items.push(user_message(&assembly.volatile));
    Json::Array(items)
}

fn user_message(volatile: &str) -> Json {
    Json::object(vec![
        ("role", Json::string("user")),
        ("content", Json::string(volatile)),
    ])
}
