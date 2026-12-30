//! Execution runtime definitions and independent per-assistant selection.
//!
//! A runtime is what executes a turn: the direct HTTP router, an ACP runtime, a
//! native CLI, Codex, a local or enterprise endpoint, a gateway or a managed
//! cloud executor. Selecting a runtime never changes the model identity or
//! credential profile; an unavailable runtime is not offered as selectable.

use crate::json::Json;

use super::model::CapabilityName;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RuntimeId {
    DirectApi,
    ZeroClawAcp,
    OpenCodeAcp,
    NativeCli,
    Codex,
    LocalOpenAiCompatible,
    EnterpriseInference,
    UnifiedGateway,
    ManagedCloud,
}

impl RuntimeId {
    pub const ALL: [RuntimeId; 9] = [
        Self::DirectApi,
        Self::ZeroClawAcp,
        Self::OpenCodeAcp,
        Self::NativeCli,
        Self::Codex,
        Self::LocalOpenAiCompatible,
        Self::EnterpriseInference,
        Self::UnifiedGateway,
        Self::ManagedCloud,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectApi => "hutch_direct",
            Self::ZeroClawAcp => "zeroclaw_acp",
            Self::OpenCodeAcp => "opencode_acp",
            Self::NativeCli => "native_cli",
            Self::Codex => "codex",
            Self::LocalOpenAiCompatible => "local_openai_compatible",
            Self::EnterpriseInference => "enterprise_inference",
            Self::UnifiedGateway => "unified_gateway",
            Self::ManagedCloud => "managed_cloud",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|id| id.as_str() == value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeKind {
    DirectHttp,
    Acp,
    Cli,
    LocalEndpoint,
    Enterprise,
    Gateway,
    ManagedCloud,
}

impl RuntimeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectHttp => "direct_http",
            Self::Acp => "acp",
            Self::Cli => "cli",
            Self::LocalEndpoint => "local_endpoint",
            Self::Enterprise => "enterprise",
            Self::Gateway => "gateway",
            Self::ManagedCloud => "managed_cloud",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeDefinition {
    pub id: RuntimeId,
    pub display_name: &'static str,
    pub kind: RuntimeKind,
    pub description: &'static str,
    /// True only for adapters wired into Hutch today. Unwired architecture
    /// entries remain visible but are not selectable.
    pub available: bool,
    pub bounded: bool,
    pub supports_cancellation: bool,
    pub requires_policy: bool,
    pub supported: Vec<CapabilityName>,
}

impl RuntimeDefinition {
    pub fn supports(&self, name: CapabilityName) -> bool {
        self.supported.contains(&name)
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(self.id.as_str())),
            ("display_name", Json::string(self.display_name)),
            ("kind", Json::string(self.kind.as_str())),
            ("description", Json::string(self.description)),
            ("available", Json::from(self.available)),
            ("bounded", Json::from(self.bounded)),
            (
                "supports_cancellation",
                Json::from(self.supports_cancellation),
            ),
            ("requires_policy", Json::from(self.requires_policy)),
            (
                "capabilities",
                Json::Array(
                    self.supported
                        .iter()
                        .map(|capability| Json::string(capability.as_str()))
                        .collect(),
                ),
            ),
        ])
    }
}

fn direct_capabilities() -> Vec<CapabilityName> {
    vec![
        CapabilityName::TextGeneration,
        CapabilityName::Streaming,
        CapabilityName::Reasoning,
        CapabilityName::EffortControls,
        CapabilityName::Tools,
        CapabilityName::StructuredOutput,
        CapabilityName::ParallelToolCalls,
        CapabilityName::ImageInput,
        CapabilityName::WebSearch,
        CapabilityName::PersistentExecution,
    ]
}

fn acp_capabilities() -> Vec<CapabilityName> {
    vec![
        CapabilityName::TextGeneration,
        CapabilityName::Streaming,
        CapabilityName::Tools,
        CapabilityName::ImageInput,
    ]
}

fn runtime(
    id: RuntimeId,
    display_name: &'static str,
    kind: RuntimeKind,
    description: &'static str,
    available: bool,
    supported: Vec<CapabilityName>,
) -> RuntimeDefinition {
    RuntimeDefinition {
        id,
        display_name,
        kind,
        description,
        available,
        bounded: true,
        supports_cancellation: true,
        requires_policy: true,
        supported,
    }
}

fn definitions() -> Vec<RuntimeDefinition> {
    let mut list = core_definitions();
    list.extend(endpoint_definitions());
    list
}

fn core_definitions() -> Vec<RuntimeDefinition> {
    vec![
        runtime(
            RuntimeId::DirectApi,
            "Hutch direct API router",
            RuntimeKind::DirectHttp,
            "The single Hutch provider router speaks the provider's HTTP API directly.",
            true,
            direct_capabilities(),
        ),
        runtime(
            RuntimeId::ZeroClawAcp,
            "ZeroClaw ACP",
            RuntimeKind::Acp,
            "The pinned ZeroClaw runtime over ACP; provider calls pass through Hutch's router.",
            true,
            acp_capabilities(),
        ),
        runtime(
            RuntimeId::OpenCodeAcp,
            "OpenCode ACP",
            RuntimeKind::Acp,
            "The pinned OpenCode coding backend over ACP; owns its own CLI login.",
            true,
            acp_capabilities(),
        ),
        runtime(
            RuntimeId::NativeCli,
            "Native provider CLI",
            RuntimeKind::Cli,
            "A provider-owned CLI runtime using documented commands, allowlisted environment and bounded execution.",
            false,
            acp_capabilities(),
        ),
        runtime(
            RuntimeId::Codex,
            "Native Codex execution",
            RuntimeKind::Cli,
            "OpenAI Codex execution through its documented interface; CLI login is not API-key auth.",
            false,
            acp_capabilities(),
        ),
    ]
}

fn endpoint_definitions() -> Vec<RuntimeDefinition> {
    vec![
        runtime(
            RuntimeId::LocalOpenAiCompatible,
            "Local OpenAI-compatible endpoint",
            RuntimeKind::LocalEndpoint,
            "A loopback OpenAI-compatible server such as Ollama, LM Studio, llama.cpp, vLLM or SGLang.",
            true,
            direct_capabilities(),
        ),
        runtime(
            RuntimeId::EnterpriseInference,
            "Enterprise inference endpoint",
            RuntimeKind::Enterprise,
            "An organisation-controlled inference endpoint with its own signing and deployment policy.",
            false,
            Vec::new(),
        ),
        runtime(
            RuntimeId::UnifiedGateway,
            "Unified gateway",
            RuntimeKind::Gateway,
            "An OpenAI-compatible gateway row in the provider catalog; never a second router.",
            false,
            direct_capabilities(),
        ),
        runtime(
            RuntimeId::ManagedCloud,
            "Managed cloud execution",
            RuntimeKind::ManagedCloud,
            "Provider-managed execution with cloud identity; requires an explicit adapter and policy.",
            false,
            Vec::new(),
        ),
    ]
}

pub fn all() -> Vec<RuntimeDefinition> {
    definitions()
}

pub fn find(id: RuntimeId) -> RuntimeDefinition {
    definitions()
        .into_iter()
        .find(|definition| definition.id == id)
        .expect("every RuntimeId has a definition")
}

pub fn all_json() -> Json {
    Json::Array(
        definitions()
            .iter()
            .map(RuntimeDefinition::to_json)
            .collect(),
    )
}

pub use super::runtime_store::*;

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
