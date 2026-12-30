//! Unified reasoning-effort vocabulary and adapter translation.
//!
//! Inputs accept `none | minimal | low | medium | high | max`, the user-facing
//! `fast | balanced | deep | max` aliases, or an explicit integer slider
//! `1..=100`. Each provider dialect gets its native wire shape: DeepSeek
//! `reasoning_effort` integer, OpenAI discrete string, OpenRouter
//! `reasoning.effort`, Anthropic `thinking.budget_tokens`.

use crate::json::Json;

use super::deepseek;
use super::registry::{ReasoningEffortSchema, model_capabilities};
use super::types::{ModelMetadata, ProviderInfo, ProviderKind};

mod canonical;
use canonical::invalid;
pub use canonical::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffortDialect {
    Disabled,
    DeepSeekInt1To100,
    OpenAiDiscrete,
    OpenRouterDiscrete,
    AnthropicThinking,
}

pub fn dialect(provider: &ProviderInfo, model: &ModelMetadata) -> EffortDialect {
    let protocol = super::definition::for_provider(provider).protocol;
    if protocol.is_anthropic_messages() {
        return EffortDialect::AnthropicThinking;
    }
    match provider.kind {
        ProviderKind::Anthropic => EffortDialect::AnthropicThinking,
        ProviderKind::OpenAi => EffortDialect::OpenAiDiscrete,
        ProviderKind::OpenRouter => EffortDialect::OpenRouterDiscrete,
        _ => match model_capabilities(provider, model).reasoning_effort_schema {
            ReasoningEffortSchema::Int1To100 => EffortDialect::DeepSeekInt1To100,
            ReasoningEffortSchema::Discrete => EffortDialect::OpenAiDiscrete,
            ReasoningEffortSchema::None => EffortDialect::Disabled,
        },
    }
}

/// Native wire value chosen for one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedEffort {
    Omit,
    Int(u8),
    OpenAi(String),
    OpenRouter(String),
    AnthropicBudget(u32),
}

impl ResolvedEffort {
    pub fn headroom_tier(&self) -> &'static str {
        match self {
            Self::Int(value) => CanonicalEffort::Slider(*value).headroom_tier(),
            Self::OpenAi(tier) | Self::OpenRouter(tier) => match tier.as_str() {
                "high" => "high",
                "medium" => "medium",
                _ => "low",
            },
            Self::AnthropicBudget(_) | Self::Omit => "low",
        }
    }
}

/// Resolved wire effort plus the canonical label recorded in the transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectiveEffort {
    pub value: ResolvedEffort,
    pub label: String,
}

impl EffectiveEffort {
    /// Discrete string for Responses `reasoning.effort` when the adapter uses
    /// a string-tier dialect.
    pub fn wire_discrete(&self) -> Option<&str> {
        match &self.value {
            ResolvedEffort::OpenAi(value) | ResolvedEffort::OpenRouter(value) => Some(value),
            _ => None,
        }
    }
}

pub fn resolve_effort(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    request: &super::routing::RunRequest,
) -> Result<Option<EffectiveEffort>, String> {
    if let Some(raw) = request.reasoning_effort.as_deref() {
        let canonical = CanonicalEffort::parse(raw)?;
        return translate(provider, model, canonical).map(Some);
    }
    if deepseek::is_deepseek_route(&provider.id, &model.id) {
        let class = deepseek::turn_class(request);
        let canonical = CanonicalEffort::parse(deepseek::effort_for_class(class))?;
        return translate(provider, model, canonical).map(Some);
    }
    Ok(None)
}

fn translate(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    canonical: CanonicalEffort,
) -> Result<EffectiveEffort, String> {
    let dialect = dialect(provider, model);
    let value = match (dialect, canonical) {
        (_, CanonicalEffort::None) if dialect == EffortDialect::OpenRouterDiscrete => {
            ResolvedEffort::OpenRouter(EFFORT_NONE.to_string())
        }
        (_, CanonicalEffort::None) => ResolvedEffort::Omit,
        (EffortDialect::Disabled, _) => {
            return Err(invalid(&format!(
                "model {} does not support reasoning effort",
                model.id
            )));
        }
        (EffortDialect::DeepSeekInt1To100, effort) => ResolvedEffort::Int(effort.deepseek_value()),
        (EffortDialect::OpenAiDiscrete, effort) => {
            ResolvedEffort::OpenAi(effort.discrete_tier().to_string())
        }
        (EffortDialect::OpenRouterDiscrete, effort) => {
            ResolvedEffort::OpenRouter(effort.discrete_tier().to_string())
        }
        (EffortDialect::AnthropicThinking, effort) => match effort.anthropic_budget() {
            Some(budget) => ResolvedEffort::AnthropicBudget(budget),
            None => ResolvedEffort::Omit,
        },
    };
    Ok(EffectiveEffort {
        value,
        label: canonical.label(),
    })
}

/// Resolve effort for the proxy path, honoring an explicit client value before
/// a configured role override or DeepSeek turn-class defaults.
pub fn proxy_effort(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    body: &Json,
) -> Result<Option<EffectiveEffort>, String> {
    proxy_effort_with_override(provider, model, body, None)
}

pub fn proxy_effort_with_override(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    body: &Json,
    role_override: Option<&str>,
) -> Result<Option<EffectiveEffort>, String> {
    if let Some(canonical) = explicit_from_body(body)? {
        return translate(provider, model, canonical).map(Some);
    }
    if let Some(raw) = role_override {
        let canonical = CanonicalEffort::parse(raw)?;
        return translate(provider, model, canonical).map(Some);
    }
    if deepseek::is_deepseek_route(&provider.id, &model.id) {
        let class = deepseek::proxy_turn_class(body);
        let canonical = CanonicalEffort::parse(deepseek::effort_for_class(class))?;
        return translate(provider, model, canonical).map(Some);
    }
    Ok(None)
}

/// Extract an explicit effort from a proxied request body. Numeric slider
/// values are accepted only as integers; floats and out-of-range values fail.
pub fn explicit_from_body(body: &Json) -> Result<Option<CanonicalEffort>, String> {
    if let Some(value) = body.get("reasoning_effort") {
        return parse_json_effort(value).map(Some);
    }
    let Some(reasoning) = body.get("reasoning") else {
        return Ok(None);
    };
    let Some(value) = reasoning.get("effort") else {
        return Ok(None);
    };
    parse_json_effort(value).map(Some)
}

fn parse_json_effort(value: &Json) -> Result<CanonicalEffort, String> {
    match value {
        Json::String(text) => CanonicalEffort::parse(text),
        Json::Int(number) => CanonicalEffort::parse(&number.to_string()),
        Json::Float(_) => Err(invalid("slider must be an integer")),
        _ => Err(invalid("effort must be a string or integer")),
    }
}

/// Required max_tokens for Anthropic thinking budgets; fails when the model
/// cannot fit the requested budget plus an output margin.
pub fn output_tokens_for(
    model: &ModelMetadata,
    base: u32,
    effort: Option<&EffectiveEffort>,
) -> Result<u32, String> {
    let Some(EffectiveEffort {
        value: ResolvedEffort::AnthropicBudget(budget),
        ..
    }) = effort
    else {
        return Ok(base);
    };
    let required = budget.saturating_add(ANTHROPIC_MIN_OUTPUT_MARGIN);
    if required > model.max_output_tokens {
        return Err(invalid(&format!(
            "thinking budget {budget} plus margin exceeds model {} max_output_tokens {}",
            model.id, model.max_output_tokens
        )));
    }
    Ok(base.max(required).min(model.max_output_tokens))
}

pub use super::effort_wire::{
    apply_parallel_policy, apply_to_entries, rejects_parallel, serialized_retry,
};

#[cfg(test)]
#[path = "effort_tests.rs"]
mod tests;
