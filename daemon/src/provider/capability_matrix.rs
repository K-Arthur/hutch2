//! Capability names, states, matrices and explicit model-route capability
//! declarations. Unknown is never an advertisement of support.

use std::collections::BTreeMap;

use crate::json::Json;

use super::runtime::RuntimeId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CapabilityName {
    TextGeneration,
    Streaming,
    Reasoning,
    EffortControls,
    Tools,
    StructuredOutput,
    ParallelToolCalls,
    ImageInput,
    ImageGeneration,
    VideoInput,
    VideoGeneration,
    AudioInput,
    AudioOutput,
    Transcription,
    SpeechSynthesis,
    RealtimeVoice,
    MusicGeneration,
    WebSearch,
    Embeddings,
    Reranking,
    PersistentExecution,
}

impl CapabilityName {
    pub const ALL: [CapabilityName; 21] = [
        Self::TextGeneration,
        Self::Streaming,
        Self::Reasoning,
        Self::EffortControls,
        Self::Tools,
        Self::StructuredOutput,
        Self::ParallelToolCalls,
        Self::ImageInput,
        Self::ImageGeneration,
        Self::VideoInput,
        Self::VideoGeneration,
        Self::AudioInput,
        Self::AudioOutput,
        Self::Transcription,
        Self::SpeechSynthesis,
        Self::RealtimeVoice,
        Self::MusicGeneration,
        Self::WebSearch,
        Self::Embeddings,
        Self::Reranking,
        Self::PersistentExecution,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TextGeneration => "text_generation",
            Self::Streaming => "streaming",
            Self::Reasoning => "reasoning",
            Self::EffortControls => "effort_controls",
            Self::Tools => "tools",
            Self::StructuredOutput => "structured_output",
            Self::ParallelToolCalls => "parallel_tool_calls",
            Self::ImageInput => "image_input",
            Self::ImageGeneration => "image_generation",
            Self::VideoInput => "video_input",
            Self::VideoGeneration => "video_generation",
            Self::AudioInput => "audio_input",
            Self::AudioOutput => "audio_output",
            Self::Transcription => "transcription",
            Self::SpeechSynthesis => "speech_synthesis",
            Self::RealtimeVoice => "realtime_voice",
            Self::MusicGeneration => "music_generation",
            Self::WebSearch => "web_search",
            Self::Embeddings => "embeddings",
            Self::Reranking => "reranking",
            Self::PersistentExecution => "persistent_execution",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|name| name.as_str() == value)
    }
}

/// Explicit support state. Unknown is not an advertisement of support.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityState {
    Supported,
    Unsupported,
    Unknown,
}

impl CapabilityState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Unsupported => "unsupported",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "supported" => Some(Self::Supported),
            "unsupported" => Some(Self::Unsupported),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }

    pub fn is_supported(self) -> bool {
        self == Self::Supported
    }
}

/// Capability states for one model on one route. Missing entries are unknown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityMatrix {
    states: BTreeMap<CapabilityName, CapabilityState>,
}

impl CapabilityMatrix {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, name: CapabilityName, state: CapabilityState) {
        self.states.insert(name, state);
    }

    pub fn state(&self, name: CapabilityName) -> CapabilityState {
        self.states
            .get(&name)
            .copied()
            .unwrap_or(CapabilityState::Unknown)
    }

    pub fn supports(&self, name: CapabilityName) -> bool {
        self.state(name).is_supported()
    }

    /// Names that are explicitly supported; unknown and unsupported excluded.
    pub fn advertised(&self) -> Vec<CapabilityName> {
        self.states
            .iter()
            .filter_map(|(name, state)| state.is_supported().then_some(*name))
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// Serialize all known capability names with their explicit state.
    pub fn to_json(&self) -> Json {
        Json::Object(
            CapabilityName::ALL
                .into_iter()
                .map(|name| {
                    (
                        name.as_str().to_string(),
                        Json::string(self.state(name).as_str()),
                    )
                })
                .collect(),
        )
    }

    /// Boolean form used by C4 route declarations: only supported is true.
    pub fn to_c4_json(&self) -> Json {
        Json::Object(
            CapabilityName::ALL
                .into_iter()
                .map(|name| (name.as_str().to_string(), Json::from(self.supports(name))))
                .collect(),
        )
    }

    /// Parse the boolean C4 form into Supported/Unsupported states.
    pub fn from_c4_bools(value: &Json, context: &str) -> Result<Self, String> {
        let entries = value
            .as_object()
            .ok_or_else(|| format!("{context}: capabilities must be an object"))?;
        let mut matrix = Self::new();
        for (key, item) in entries {
            let name = CapabilityName::parse(key)
                .ok_or_else(|| format!("{context}: capabilities has unknown name {key}"))?;
            let supported = item
                .as_bool()
                .ok_or_else(|| format!("{context}: capabilities.{key} must be a boolean"))?;
            matrix.set(
                name,
                if supported {
                    CapabilityState::Supported
                } else {
                    CapabilityState::Unsupported
                },
            );
        }
        Ok(matrix)
    }

    /// Combine two matrices conservatively: a capability is supported only
    /// when both sides support it, unknown if either side is unknown.
    pub fn intersect(&self, other: &Self) -> Self {
        let mut out = Self::new();
        for name in CapabilityName::ALL {
            let left = self.state(name);
            let right = other.state(name);
            let state = match (left, right) {
                (CapabilityState::Supported, CapabilityState::Supported) => {
                    CapabilityState::Supported
                }
                (CapabilityState::Unsupported, _) | (_, CapabilityState::Unsupported) => {
                    CapabilityState::Unsupported
                }
                _ => CapabilityState::Unknown,
            };
            out.set(name, state);
        }
        out
    }
}

/// Explicit capability declaration for one model on one runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRouteCapability {
    pub runtime: String,
    pub capabilities: CapabilityMatrix,
}

impl ModelRouteCapability {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("runtime", Json::string(&self.runtime)),
            ("capabilities", self.capabilities.to_c4_json()),
        ])
    }

    pub fn from_json(value: &Json, context: &str) -> Result<Self, String> {
        let entries = value
            .as_object()
            .ok_or_else(|| format!("{context}: route must be an object"))?;
        for (key, _) in entries {
            if !matches!(key.as_str(), "runtime" | "capabilities") {
                return Err(format!("{context}: route has unknown field {key}"));
            }
        }
        let runtime = value
            .get("runtime")
            .and_then(Json::as_str)
            .filter(|text| RuntimeId::parse(text).is_some())
            .ok_or_else(|| format!("{context}: route runtime must be a known runtime id"))?
            .to_string();
        let capabilities = value
            .get("capabilities")
            .ok_or_else(|| format!("{context}: route is missing capabilities"))?;
        Ok(Self {
            runtime,
            capabilities: CapabilityMatrix::from_c4_bools(capabilities, context)?,
        })
    }
}
