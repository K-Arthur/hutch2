//! Provider-neutral model capability registry.
//!
//! Derives explicit capabilities (`supports_vision`,
//! `supports_tool_image_results`, `supports_parallel_tool_calls`,
//! `supports_responses_api`, `supports_persistent_mode`,
//! `reasoning_effort_schema`, `context_window`, `supports_prompt_caching`,
//! optional `off_peak_window`) from C4 metadata plus canonical model presets.

use crate::json::Json;

use super::types::{ModelMetadata, ProviderInfo, ProviderKind};

pub const DEEPSEEK_CANONICAL_ID: &str = "deepseek-v4.1-flash";
pub const DEEPSEEK_DIRECT_ID: &str = "deepseek-v4.1-flash-1214";
pub const DEEPSEEK_OPENROUTER_ID: &str = "deepseek/deepseek-v4.1-flash-1214";

/// Native reasoning-effort shape a model adapter must serialize.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasoningEffortSchema {
    None,
    Discrete,
    Int1To100,
}

impl ReasoningEffortSchema {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Discrete => "discrete",
            Self::Int1To100 => "int_1_100",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "none" => Some(Self::None),
            "discrete" => Some(Self::Discrete),
            "int_1_100" => Some(Self::Int1To100),
            _ => None,
        }
    }
}

/// Parallel tool-call behavior declared by an endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParallelToolCalls {
    Supported,
    Serialized,
    Unknown,
}

impl ParallelToolCalls {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Serialized => "serialized",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "supported" => Some(Self::Supported),
            "serialized" => Some(Self::Serialized),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }

    /// Only endpoints that explicitly advertise parallel calls get the
    /// `parallel_tool_calls: true` request flag.
    pub fn sends_parallel_true(self) -> bool {
        self == Self::Supported
    }
}

pub use super::registry_window::OffPeakWindow;

/// Explicit effective capabilities for one configured model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelCapabilities {
    pub canonical_id: String,
    pub aliases: Vec<String>,
    pub context_window: u32,
    pub max_output_tokens: u32,
    pub supports_vision: bool,
    pub supports_tool_image_results: bool,
    pub supports_parallel_tool_calls: ParallelToolCalls,
    pub supports_responses_api: bool,
    pub supports_persistent_mode: bool,
    pub reasoning_effort_schema: ReasoningEffortSchema,
    pub supports_prompt_caching: bool,
    pub off_peak_window: Option<OffPeakWindow>,
}

impl ModelCapabilities {
    /// Attach an optional off-peak window to this capability profile.
    pub fn with_off_peak_window(mut self, window: OffPeakWindow) -> Self {
        self.off_peak_window = Some(window);
        self
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("canonical_id", Json::string(&self.canonical_id)),
            (
                "aliases",
                Json::Array(self.aliases.iter().map(Json::string).collect()),
            ),
            ("context_window", Json::from(self.context_window)),
            ("max_output_tokens", Json::from(self.max_output_tokens)),
            ("supports_vision", Json::from(self.supports_vision)),
            (
                "supports_tool_image_results",
                Json::from(self.supports_tool_image_results),
            ),
            (
                "supports_parallel_tool_calls",
                Json::from(self.supports_parallel_tool_calls.sends_parallel_true()),
            ),
            (
                "parallel_tool_calls",
                Json::string(self.supports_parallel_tool_calls.as_str()),
            ),
            (
                "supports_responses_api",
                Json::from(self.supports_responses_api),
            ),
            (
                "supports_persistent_mode",
                Json::from(self.supports_persistent_mode),
            ),
            (
                "reasoning_effort_schema",
                Json::string(self.reasoning_effort_schema.as_str()),
            ),
            (
                "supports_prompt_caching",
                Json::from(self.supports_prompt_caching),
            ),
            (
                "off_peak_window",
                self.off_peak_window
                    .as_ref()
                    .map(OffPeakWindow::to_json)
                    .unwrap_or(Json::Null),
            ),
        ])
    }
}

pub use super::registry_presets::*;

/// Derive explicit effective capabilities for one model from C4 metadata and
/// matching presets. Live metadata remains the source of truth for vision,
/// caching, Responses/Persistent verification and context window.
pub fn model_capabilities(provider: &ProviderInfo, model: &ModelMetadata) -> ModelCapabilities {
    let preset = preset_for(&model.id);
    let declares_vision = model.modalities.iter().any(|value| value == "image")
        && model
            .supported_parameters
            .iter()
            .any(|value| value == "vision");
    let supports_vision = declares_vision;
    let supports_responses_api = model
        .responses_api
        .as_ref()
        .is_some_and(|api| api.supported);
    let supports_persistent_mode = model.supports_persistent();
    let reasoning_effort_schema = reasoning_schema(provider, model, preset);
    let supports_parallel_tool_calls = parallel_capability(provider.kind, model, preset);
    ModelCapabilities {
        canonical_id: preset
            .map(|value| value.canonical_id.to_string())
            .unwrap_or_else(|| model.id.clone()),
        aliases: preset
            .map(|value| {
                value
                    .aliases
                    .iter()
                    .map(|alias| (*alias).to_string())
                    .collect()
            })
            .unwrap_or_default(),
        context_window: model.context_length,
        max_output_tokens: model.max_output_tokens,
        supports_vision,
        supports_tool_image_results: supports_vision,
        supports_parallel_tool_calls,
        supports_responses_api,
        supports_persistent_mode,
        reasoning_effort_schema,
        supports_prompt_caching: model.caching.supported,
        off_peak_window: None,
    }
}

fn reasoning_schema(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    preset: Option<&'static ModelPreset>,
) -> ReasoningEffortSchema {
    if let Some(preset) = preset {
        if preset.canonical_id == DEEPSEEK_CANONICAL_ID {
            return deepseek_wire_schema(provider);
        }
        return preset.reasoning_effort_schema;
    }
    if !model
        .supported_parameters
        .iter()
        .any(|value| value == "reasoning")
    {
        return ReasoningEffortSchema::None;
    }
    if super::deepseek::is_deepseek_route(&provider.id, &model.id)
        && deepseek_numeric_dialect(provider)
    {
        ReasoningEffortSchema::Int1To100
    } else {
        ReasoningEffortSchema::Discrete
    }
}

/// The DeepSeek family speaks the integer `1..=100` slider only on a direct
/// DeepSeek route or a custom DeepSeek-compatible gateway. Named multi-model
/// gateways (OpenRouter, Command Code, OpenCode Go) and OpenAI/Anthropic
/// adapters take the discrete effort tiers their live metadata declares.
fn deepseek_wire_schema(provider: &ProviderInfo) -> ReasoningEffortSchema {
    if provider.kind == ProviderKind::Other && deepseek_numeric_dialect(provider) {
        ReasoningEffortSchema::Int1To100
    } else {
        ReasoningEffortSchema::Discrete
    }
}

fn deepseek_numeric_dialect(provider: &ProviderInfo) -> bool {
    provider.kind == ProviderKind::Other
        && (provider.id.eq_ignore_ascii_case("deepseek")
            || super::directory::entry_for(provider).is_none())
}

fn parallel_capability(
    kind: ProviderKind,
    model: &ModelMetadata,
    preset: Option<&'static ModelPreset>,
) -> ParallelToolCalls {
    if let Some(preset) = preset {
        return preset.supports_parallel_tool_calls;
    }
    let has_tools = model
        .supported_parameters
        .iter()
        .any(|value| value == "tools")
        || model.tool_formats.iter().any(|format| format != "none");
    if !has_tools {
        return ParallelToolCalls::Serialized;
    }
    match kind {
        ProviderKind::OpenAi | ProviderKind::Anthropic => ParallelToolCalls::Supported,
        _ => ParallelToolCalls::Unknown,
    }
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
