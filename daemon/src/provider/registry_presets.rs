//! Built-in model presets, aliases and canonical id matching.

use super::registry::{
    DEEPSEEK_CANONICAL_ID, DEEPSEEK_DIRECT_ID, DEEPSEEK_OPENROUTER_ID, ParallelToolCalls,
    ReasoningEffortSchema,
};
use super::types::{ModelMetadata, ProviderKind};

#[derive(Clone, Copy, Debug)]
pub struct ModelPreset {
    pub canonical_id: &'static str,
    pub aliases: &'static [&'static str],
    pub supports_vision: bool,
    pub supports_tool_image_results: bool,
    pub supports_parallel_tool_calls: ParallelToolCalls,
    pub supports_responses_api: bool,
    pub supports_persistent_mode: bool,
    pub reasoning_effort_schema: ReasoningEffortSchema,
    pub supports_prompt_caching: bool,
}

const DEEPSEEK_ALIASES: &[&str] = &[
    "deepseek-flash",
    "deepseek-v4.1-flash-1214",
    "deepseek/deepseek-v4.1-flash-1214",
    "deepseek/deepseek-v4.1-flash",
];
const CLAUDE_SONNET_ALIASES: &[&str] = &[
    "claude-sonnet-4-5",
    "claude-sonnet-4-5-20250929",
    "anthropic/claude-sonnet-4-5",
];
const GPT_ALIASES: &[&str] = &["gpt-5.1", "openai/gpt-5.1"];
const GEMINI_ALIASES: &[&str] = &["gemini-2.5-pro", "google/gemini-2.5-pro"];

pub static PRESETS: &[ModelPreset] = &[
    ModelPreset {
        canonical_id: DEEPSEEK_CANONICAL_ID,
        aliases: DEEPSEEK_ALIASES,
        supports_vision: true,
        supports_tool_image_results: true,
        supports_parallel_tool_calls: ParallelToolCalls::Supported,
        supports_responses_api: false,
        supports_persistent_mode: false,
        reasoning_effort_schema: ReasoningEffortSchema::Int1To100,
        supports_prompt_caching: true,
    },
    ModelPreset {
        canonical_id: "claude-sonnet-4-5",
        aliases: CLAUDE_SONNET_ALIASES,
        supports_vision: true,
        supports_tool_image_results: true,
        supports_parallel_tool_calls: ParallelToolCalls::Supported,
        supports_responses_api: false,
        supports_persistent_mode: false,
        reasoning_effort_schema: ReasoningEffortSchema::Discrete,
        supports_prompt_caching: true,
    },
    ModelPreset {
        canonical_id: "gpt-5.1",
        aliases: GPT_ALIASES,
        supports_vision: true,
        supports_tool_image_results: true,
        supports_parallel_tool_calls: ParallelToolCalls::Supported,
        supports_responses_api: true,
        supports_persistent_mode: true,
        reasoning_effort_schema: ReasoningEffortSchema::Discrete,
        supports_prompt_caching: true,
    },
    ModelPreset {
        canonical_id: "gemini-2.5-pro",
        aliases: GEMINI_ALIASES,
        supports_vision: true,
        supports_tool_image_results: true,
        supports_parallel_tool_calls: ParallelToolCalls::Supported,
        supports_responses_api: false,
        supports_persistent_mode: false,
        reasoning_effort_schema: ReasoningEffortSchema::Discrete,
        supports_prompt_caching: false,
    },
];

pub fn preset_for(model_id: &str) -> Option<&'static ModelPreset> {
    let needle = model_id.trim().to_ascii_lowercase();
    PRESETS.iter().find(|preset| {
        preset.canonical_id.eq_ignore_ascii_case(&needle)
            || preset
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(&needle))
    })
}

/// Resolve canonical aliases before routing/pinning while keeping the actual
/// provider-served id untouched when it is not a known alias.
pub fn resolve_alias(provider_id: &str, kind: ProviderKind, requested: &str) -> String {
    let trimmed = requested.trim();
    let preset = preset_for(trimmed);
    if preset.is_some_and(|preset| preset.canonical_id == DEEPSEEK_CANONICAL_ID) {
        return match kind {
            ProviderKind::OpenRouter => DEEPSEEK_OPENROUTER_ID.to_string(),
            ProviderKind::OpenAi | ProviderKind::Anthropic => trimmed.to_string(),
            _ => DEEPSEEK_DIRECT_ID.to_string(),
        };
    }
    if provider_id.is_empty() {
        return trimmed.to_string();
    }
    trimmed.to_string()
}

/// True when two ids name the same configured model, including canonical
/// aliases (`deepseek-flash` matches `deepseek/deepseek-v4.1-flash-1214`).
pub fn model_id_matches(candidate: &str, requested: &str) -> bool {
    if candidate.eq_ignore_ascii_case(requested) {
        return true;
    }
    match (preset_for(candidate), preset_for(requested)) {
        (Some(left), Some(right)) => left.canonical_id == right.canonical_id,
        _ => false,
    }
}

pub fn find_model<'a>(models: &'a [ModelMetadata], requested: &str) -> Option<&'a ModelMetadata> {
    models
        .iter()
        .find(|model| model_id_matches(&model.id, requested))
}

/// Model ids/aliases surfaced by the registry for the handoff manifest.
pub fn supported_model_names() -> Vec<String> {
    let mut names = Vec::new();
    for preset in PRESETS {
        names.push(preset.canonical_id.to_string());
        for alias in preset.aliases {
            if !names.iter().any(|name| name == alias) {
                names.push((*alias).to_string());
            }
        }
    }
    names.push(DEEPSEEK_DIRECT_ID.to_string());
    names.push(DEEPSEEK_OPENROUTER_ID.to_string());
    names
}
