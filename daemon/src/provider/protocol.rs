//! Provider wire protocols and the capabilities each shared adapter actually
//! implements. Native APIs, OpenAI-compatible endpoints and
//! Anthropic-compatible endpoints stay distinct so catalog metadata never
//! presents a compatibility shim as a first-party protocol.

use super::types::ProviderKind;

/// API protocol an adapter speaks. A provider definition names exactly one
/// primary protocol; capabilities come from the adapter, never guessed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderProtocol {
    OpenAiChatCompletions,
    OpenAiResponses,
    OpenAiCompatible,
    AnthropicMessages,
    AnthropicCompatible,
    GeminiNative,
    GeminiOpenAiCompat,
    BedrockConverse,
    BedrockMantle,
    VertexAnthropic,
    AzureOpenAi,
    OllamaNative,
    LmStudioNative,
    Acp,
    NativeCli,
    Codex,
    ManagedCloud,
    Gateway,
}

impl ProviderProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiChatCompletions => "openai_chat_completions",
            Self::OpenAiResponses => "openai_responses",
            Self::OpenAiCompatible => "openai_compatible",
            Self::AnthropicMessages => "anthropic_messages",
            Self::AnthropicCompatible => "anthropic_compatible",
            Self::GeminiNative => "gemini_native",
            Self::GeminiOpenAiCompat => "gemini_openai_compat",
            Self::BedrockConverse => "bedrock_converse",
            Self::BedrockMantle => "bedrock_mantle",
            Self::VertexAnthropic => "vertex_anthropic",
            Self::AzureOpenAi => "azure_openai",
            Self::OllamaNative => "ollama_native",
            Self::LmStudioNative => "lmstudio_native",
            Self::Acp => "acp",
            Self::NativeCli => "native_cli",
            Self::Codex => "codex",
            Self::ManagedCloud => "managed_cloud",
            Self::Gateway => "gateway",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "openai_chat_completions" => Self::OpenAiChatCompletions,
            "openai_responses" => Self::OpenAiResponses,
            "openai_compatible" => Self::OpenAiCompatible,
            "anthropic_messages" => Self::AnthropicMessages,
            "anthropic_compatible" => Self::AnthropicCompatible,
            "gemini_native" => Self::GeminiNative,
            "gemini_openai_compat" => Self::GeminiOpenAiCompat,
            "bedrock_converse" => Self::BedrockConverse,
            "bedrock_mantle" => Self::BedrockMantle,
            "vertex_anthropic" => Self::VertexAnthropic,
            "azure_openai" => Self::AzureOpenAi,
            "ollama_native" => Self::OllamaNative,
            "lmstudio_native" => Self::LmStudioNative,
            "acp" => Self::Acp,
            "native_cli" => Self::NativeCli,
            "codex" => Self::Codex,
            "managed_cloud" => Self::ManagedCloud,
            "gateway" => Self::Gateway,
            _ => return None,
        })
    }

    /// True when the protocol is an OpenAI-compatible compatibility shim
    /// rather than the vendor's own first-party API.
    pub fn is_openai_compatible(self) -> bool {
        matches!(
            self,
            Self::OpenAiCompatible | Self::GeminiOpenAiCompat | Self::BedrockMantle
        )
    }

    /// True for Anthropic's Messages wire, native or compatible.
    pub fn is_anthropic_messages(self) -> bool {
        matches!(
            self,
            Self::AnthropicMessages | Self::AnthropicCompatible | Self::VertexAnthropic
        )
    }

    /// True when the direct Hutch router has a shared request/response
    /// adapter for this protocol. Architecture-only protocols stay catalog
    /// rows with an honest unsupported status instead of pretending to run.
    pub fn has_direct_wire(self) -> bool {
        matches!(
            self,
            Self::OpenAiChatCompletions
                | Self::OpenAiCompatible
                | Self::AnthropicMessages
                | Self::AnthropicCompatible
                | Self::GeminiNative
                | Self::GeminiOpenAiCompat
                | Self::AzureOpenAi
                | Self::Gateway
                | Self::BedrockMantle
        )
    }
}

impl ProviderKind {
    /// The default wire protocol for an existing provider kind.
    pub fn default_protocol(self) -> ProviderProtocol {
        match self {
            Self::Anthropic => ProviderProtocol::AnthropicMessages,
            Self::OpenAi => ProviderProtocol::OpenAiChatCompletions,
            Self::OpenRouter => ProviderProtocol::OpenAiCompatible,
            Self::Ollama => ProviderProtocol::OllamaNative,
            Self::LmStudio => ProviderProtocol::LmStudioNative,
            Self::Local | Self::Other => ProviderProtocol::OpenAiCompatible,
        }
    }
}

/// What one protocol adapter actually implements today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtocolSupport {
    pub streaming: bool,
    pub tools: bool,
    pub images: bool,
    pub responses: bool,
}

pub fn protocol_support(protocol: ProviderProtocol) -> ProtocolSupport {
    match protocol {
        ProviderProtocol::OpenAiResponses => ProtocolSupport {
            streaming: true,
            tools: true,
            images: true,
            responses: true,
        },
        ProviderProtocol::OpenAiChatCompletions
        | ProviderProtocol::OpenAiCompatible
        | ProviderProtocol::GeminiOpenAiCompat
        | ProviderProtocol::AzureOpenAi
        | ProviderProtocol::Gateway
        | ProviderProtocol::BedrockMantle => ProtocolSupport {
            streaming: true,
            tools: true,
            images: true,
            responses: false,
        },
        ProviderProtocol::AnthropicMessages
        | ProviderProtocol::AnthropicCompatible
        | ProviderProtocol::VertexAnthropic => ProtocolSupport {
            streaming: false,
            tools: true,
            images: true,
            responses: false,
        },
        ProviderProtocol::GeminiNative => ProtocolSupport {
            streaming: false,
            tools: true,
            images: true,
            responses: false,
        },
        ProviderProtocol::BedrockConverse => ProtocolSupport {
            streaming: false,
            tools: true,
            images: true,
            responses: false,
        },
        ProviderProtocol::OllamaNative | ProviderProtocol::LmStudioNative => ProtocolSupport {
            streaming: false,
            tools: true,
            images: true,
            responses: false,
        },
        ProviderProtocol::Acp
        | ProviderProtocol::NativeCli
        | ProviderProtocol::Codex
        | ProviderProtocol::ManagedCloud => ProtocolSupport {
            streaming: false,
            tools: true,
            images: false,
            responses: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_names_round_trip_and_classify_compatible_wires() {
        for protocol in [
            ProviderProtocol::OpenAiChatCompletions,
            ProviderProtocol::OpenAiResponses,
            ProviderProtocol::OpenAiCompatible,
            ProviderProtocol::AnthropicMessages,
            ProviderProtocol::AnthropicCompatible,
            ProviderProtocol::GeminiNative,
            ProviderProtocol::GeminiOpenAiCompat,
            ProviderProtocol::BedrockConverse,
            ProviderProtocol::BedrockMantle,
            ProviderProtocol::VertexAnthropic,
            ProviderProtocol::AzureOpenAi,
            ProviderProtocol::OllamaNative,
            ProviderProtocol::LmStudioNative,
            ProviderProtocol::Acp,
            ProviderProtocol::NativeCli,
            ProviderProtocol::Codex,
            ProviderProtocol::ManagedCloud,
            ProviderProtocol::Gateway,
        ] {
            assert_eq!(ProviderProtocol::parse(protocol.as_str()), Some(protocol));
        }
        assert!(ProviderProtocol::OpenAiCompatible.is_openai_compatible());
        assert!(!ProviderProtocol::OpenAiChatCompletions.is_openai_compatible());
        assert!(ProviderProtocol::AnthropicCompatible.is_anthropic_messages());
        assert!(ProviderProtocol::AnthropicCompatible.has_direct_wire());
        assert!(!ProviderProtocol::BedrockConverse.has_direct_wire());
    }
}
