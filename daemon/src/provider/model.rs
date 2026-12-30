//! Provider-independent model identity and conservative capability derivation
//! at model-and-route level.

use crate::json::Json;

use super::definition::ProviderDefinition;
use super::registry::{self, ParallelToolCalls, ReasoningEffortSchema};
use super::runtime::RuntimeDefinition;
use super::types::{ModelMetadata, ProviderInfo, ProviderKind};

pub use super::capability_matrix::{
    CapabilityMatrix, CapabilityName, CapabilityState, ModelRouteCapability,
};

/// Provider-independent identity for a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelIdentity {
    pub canonical_id: String,
    pub aliases: Vec<String>,
}

impl ModelIdentity {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("canonical_id", Json::string(&self.canonical_id)),
            (
                "aliases",
                Json::Array(self.aliases.iter().map(Json::string).collect()),
            ),
        ])
    }
}

/// Derive the canonical identity and alias set for a configured model.
pub fn identity_for(provider_id: &str, kind: ProviderKind, model: &ModelMetadata) -> ModelIdentity {
    if let Some(canonical) = &model.canonical_id {
        let mut aliases = model.aliases.clone();
        if !aliases.iter().any(|alias| alias == &model.id) {
            aliases.push(model.id.clone());
        }
        return ModelIdentity {
            canonical_id: canonical.clone(),
            aliases,
        };
    }
    let preset = registry::preset_for(&model.id);
    let canonical_id = preset
        .map(|value| value.canonical_id.to_string())
        .unwrap_or_else(|| model.id.clone());
    let mut aliases = vec![model.id.clone()];
    if let Some(preset) = preset {
        for alias in preset.aliases {
            push_alias(&mut aliases, alias);
        }
    }
    let resolved = registry::resolve_alias(provider_id, kind, &model.id);
    push_alias(&mut aliases, &resolved);
    ModelIdentity {
        canonical_id,
        aliases,
    }
}

fn push_alias(aliases: &mut Vec<String>, alias: &str) {
    if !aliases
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(alias))
    {
        aliases.push(alias.to_string());
    }
}

/// Derive model-level capabilities conservatively from live metadata.
pub fn model_capability_matrix(provider: &ProviderInfo, model: &ModelMetadata) -> CapabilityMatrix {
    let derived = registry::model_capabilities(provider, model);
    let mut matrix = CapabilityMatrix::new();
    set_text_capabilities(&mut matrix, model, &derived);
    set_tool_capabilities(&mut matrix, model, &derived);
    set_media_capabilities(&mut matrix, provider, model, &derived);
    set_unimplemented_capabilities(&mut matrix);
    matrix
}

fn has_param(model: &ModelMetadata, name: &str) -> bool {
    model.supported_parameters.iter().any(|value| value == name)
}

fn has_modality(model: &ModelMetadata, name: &str) -> bool {
    model.modalities.iter().any(|value| value == name)
}

fn set_text_capabilities(
    matrix: &mut CapabilityMatrix,
    model: &ModelMetadata,
    derived: &registry::ModelCapabilities,
) {
    matrix.set(
        CapabilityName::TextGeneration,
        if has_modality(model, "text") {
            CapabilityState::Supported
        } else {
            CapabilityState::Unknown
        },
    );
    let streaming = has_param(model, "streaming")
        || model
            .responses_api
            .as_ref()
            .is_some_and(|api| api.streaming);
    matrix.set(
        CapabilityName::Streaming,
        if streaming {
            CapabilityState::Supported
        } else {
            CapabilityState::Unknown
        },
    );
    matrix.set(
        CapabilityName::Reasoning,
        param_state(has_param(model, "reasoning")),
    );
    let reasoning = has_param(model, "reasoning");
    matrix.set(
        CapabilityName::EffortControls,
        if derived.reasoning_effort_schema != ReasoningEffortSchema::None && reasoning {
            CapabilityState::Supported
        } else if reasoning {
            CapabilityState::Unsupported
        } else {
            CapabilityState::Unknown
        },
    );
}

fn set_tool_capabilities(
    matrix: &mut CapabilityMatrix,
    model: &ModelMetadata,
    derived: &registry::ModelCapabilities,
) {
    let declares_tools =
        has_param(model, "tools") && model.tool_formats.iter().any(|format| format != "none");
    matrix.set(CapabilityName::Tools, param_state(declares_tools));
    matrix.set(
        CapabilityName::StructuredOutput,
        param_state(has_param(model, "structured_outputs")),
    );
    matrix.set(
        CapabilityName::ParallelToolCalls,
        match derived.supports_parallel_tool_calls {
            ParallelToolCalls::Supported => CapabilityState::Supported,
            ParallelToolCalls::Serialized => CapabilityState::Unsupported,
            ParallelToolCalls::Unknown => CapabilityState::Unknown,
        },
    );
}

fn set_media_capabilities(
    matrix: &mut CapabilityMatrix,
    provider: &ProviderInfo,
    model: &ModelMetadata,
    derived: &registry::ModelCapabilities,
) {
    matrix.set(
        CapabilityName::ImageInput,
        if derived.supports_vision {
            CapabilityState::Supported
        } else {
            CapabilityState::Unsupported
        },
    );
    matrix.set(
        CapabilityName::VideoInput,
        if has_modality(model, "video") {
            CapabilityState::Unknown
        } else {
            CapabilityState::Unsupported
        },
    );
    matrix.set(
        CapabilityName::AudioInput,
        if has_modality(model, "audio") || has_param(model, "audio") {
            CapabilityState::Unknown
        } else {
            CapabilityState::Unsupported
        },
    );
    matrix.set(
        CapabilityName::PersistentExecution,
        if derived.supports_persistent_mode {
            CapabilityState::Supported
        } else {
            CapabilityState::Unsupported
        },
    );
    matrix.set(
        CapabilityName::WebSearch,
        if provider.kind == ProviderKind::OpenRouter {
            CapabilityState::Supported
        } else {
            CapabilityState::Unsupported
        },
    );
}

fn set_unimplemented_capabilities(matrix: &mut CapabilityMatrix) {
    for unsupported in [
        CapabilityName::ImageGeneration,
        CapabilityName::VideoGeneration,
        CapabilityName::AudioOutput,
        CapabilityName::Transcription,
        CapabilityName::SpeechSynthesis,
        CapabilityName::RealtimeVoice,
        CapabilityName::MusicGeneration,
        CapabilityName::Embeddings,
        CapabilityName::Reranking,
    ] {
        matrix.set(unsupported, CapabilityState::Unsupported);
    }
}

fn param_state(present: bool) -> CapabilityState {
    if present {
        CapabilityState::Supported
    } else {
        CapabilityState::Unsupported
    }
}

/// Effective capabilities for a model on one runtime. An explicit route
/// declaration wins; otherwise the model matrix is intersected with the
/// runtime's declared supported capabilities.
pub fn route_capability_matrix(
    provider: &ProviderDefinition,
    runtime: &RuntimeDefinition,
    provider_info: &ProviderInfo,
    model: &ModelMetadata,
) -> CapabilityMatrix {
    if let Some(route) = model
        .route_capabilities
        .iter()
        .find(|route| route.runtime == runtime.id.as_str())
    {
        return route.capabilities.clone();
    }
    let model_matrix = model_capability_matrix(provider_info, model);
    let runtime_matrix = runtime_capability_matrix(runtime);
    let _ = provider;
    model_matrix.intersect(&runtime_matrix)
}

fn runtime_capability_matrix(runtime: &RuntimeDefinition) -> CapabilityMatrix {
    let mut matrix = CapabilityMatrix::new();
    for name in CapabilityName::ALL {
        let state = if runtime.supports(name) {
            CapabilityState::Supported
        } else {
            CapabilityState::Unsupported
        };
        matrix.set(name, state);
    }
    matrix
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
