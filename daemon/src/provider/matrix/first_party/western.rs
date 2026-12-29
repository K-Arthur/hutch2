//! First-party model providers with Western headquarters or global APIs.

use crate::provider::auth::AuthKind;
use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    AuthRoute, AuthStatus, BillingMode, IntegrationGroup, ModelsShape, PriceSource,
    ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::types::ProviderKind;

pub(super) const OPENAI_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "OpenAI Platform API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Platform API key billed directly to the OpenAI project; organization and project headers are supported.",
    ),
    AuthRoute::new(
        AuthKind::OAuth,
        "Sign in with ChatGPT / Codex",
        AuthStatus::Partial,
        BillingMode::Subscription,
        "Eligible ChatGPT plans use a separate account and allowance; Hutch cannot run tasks on it yet and never treats it as an API key.",
    )
    .with_alternative("OpenAI Platform API key for metered tasks"),
];

pub(super) const ANTHROPIC_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Anthropic API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Anthropic Console key billed per token; workspace id header is supported.",
    ),
    AuthRoute::new(
        AuthKind::CliSession,
        "Claude CLI session",
        AuthStatus::Partial,
        BillingMode::Subscription,
        "Claude CLI owns its login session; Hutch never reads, copies or refreshes its private tokens. The bounded CLI runtime is defined but not enabled for router turns.",
    )
    .with_alternative("Anthropic API key"),
    AuthRoute::new(
        AuthKind::OAuth,
        "Claude.ai plan sign-in",
        AuthStatus::Prohibited,
        BillingMode::Subscription,
        "Anthropic does not allow third-party apps to sign in with Claude.ai accounts or reuse plan credentials.",
    )
    .with_alternative("Anthropic API key or the provider-owned Claude CLI login"),
];

pub(super) const GOOGLE_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Gemini API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Google AI Studio key; requests use x-goog-api-key against the native Gemini API.",
    ),
    AuthRoute::new(
        AuthKind::OAuth,
        "Google AI Ultra consumer sign-in",
        AuthStatus::Unverified,
        BillingMode::Subscription,
        "Not implemented: current Google terms and supported authorization methods must be verified before adding consumer CLI OAuth. Do not reuse Antigravity logins or tokens.",
    )
    .with_alternative("Gemini API key or Google Vertex ADC"),
];

pub(super) const XAI_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "xAI API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "xAI API key; API credits are billed separately from any subscription.",
    ),
    AuthRoute::new(
        AuthKind::OAuth,
        "SuperGrok / X Premium OAuth",
        AuthStatus::Unverified,
        BillingMode::Subscription,
        "Eligibility is decided by xAI and Hutch has no registered OAuth client; ambient credential files are never read.",
    )
    .with_alternative("xAI API key"),
];

pub(super) const COPILOT_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::OAuth,
    "GitHub Copilot device flow",
    AuthStatus::Restricted,
    BillingMode::Subscription,
    "GitHub Copilot subscription terms and token exchange need security review; Hutch does not exchange or copy GitHub tokens.",
)
.with_alternative("Use a provider API key such as OpenAI or Anthropic")];

pub(super) const VYDRA_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::ApiKey,
    "Vydra API key",
    AuthStatus::Restricted,
    BillingMode::ThirdParty,
    "Vydra exposes media generation routes, not a chat model API; Hutch has no native media adapter wired.",
)
.with_alternative("Use a chat provider for text or an MCP media preset")];

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        default_model: Some("gpt-5.1"),
        organization_header: Some("OpenAI-Organization"),
        project_header: Some("OpenAI-Project"),
        auth: OPENAI_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::SpeechSynthesis,
            CapabilityName::Transcription,
            CapabilityName::RealtimeVoice,
            CapabilityName::WebSearch,
            CapabilityName::Embeddings,
        ],
        notes: "API key billing and ChatGPT/Codex plan usage are separate accounts; Responses API is verified per model.",
        ..integration(
            "openai",
            "OpenAI",
            IntegrationGroup::FirstParty,
            ProviderKind::OpenAi,
            ProviderProtocol::OpenAiChatCompletions,
            "https://api.openai.com/v1",
            PriceSource::RateSheet(&["openai"]),
        )
    },
    ProviderIntegration {
        default_model: Some("claude-sonnet-4-5-20250929"),
        organization_header: Some("anthropic-workspace-id"),
        auth: ANTHROPIC_ROUTES,
        capabilities: WIRE_ANTHROPIC,
        not_wired: &[
            CapabilityName::WebSearch,
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::SpeechSynthesis,
            CapabilityName::Transcription,
            CapabilityName::MusicGeneration,
        ],
        notes: "Native Messages API. ACP proxy still fails closed for Anthropic; Claude plan sign-in is prohibited.",
        ..integration(
            "anthropic",
            "Anthropic",
            IntegrationGroup::FirstParty,
            ProviderKind::Anthropic,
            ProviderProtocol::AnthropicMessages,
            "https://api.anthropic.com/v1",
            PriceSource::RateSheet(&["anthropic"]),
        )
    },
    ProviderIntegration {
        api_base: Some("https://generativelanguage.googleapis.com/v1beta"),
        models_url: Some("https://generativelanguage.googleapis.com/v1beta/models"),
        models_shape: ModelsShape::GeminiNative,
        api_version: Some("v1beta"),
        auth: GOOGLE_ROUTES,
        capabilities: WIRE_GEMINI,
        not_wired: &[
            CapabilityName::WebSearch,
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::SpeechSynthesis,
            CapabilityName::MusicGeneration,
        ],
        endpoints: &[crate::provider::matrix::model::EndpointVariant::new(
            "global",
            "Gemini API (global)",
            "https://generativelanguage.googleapis.com/v1beta",
            None,
            "Native Gemini API; model ids are sent without the models/ prefix.",
        )],
        notes: "Native Gemini API with x-goog-api-key auth; consumer CLI OAuth is deliberately not implemented pending terms verification.",
        ..integration(
            "google",
            "Google Gemini",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::GeminiNative,
            "https://generativelanguage.googleapis.com/v1beta",
            PriceSource::RateSheet(&["google"]),
        )
    },
    ProviderIntegration {
        aliases: &["grok"],
        organization_header: None,
        auth: XAI_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::WebSearch,
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::SpeechSynthesis,
            CapabilityName::Transcription,
            CapabilityName::RealtimeVoice,
        ],
        notes: "Canonical xai id; docs.x.ai redirects to docs.grok.com but api.x.ai stays until a verified route test approves the change. Search/image/video/speech exist upstream but are not wired here.",
        ..integration(
            "xai",
            "xAI (Grok)",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiChatCompletions,
            "https://api.x.ai/v1",
            PriceSource::RateSheet(&["xai"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "OpenAI-compatible chat completions; no audio/TTS/STT adapter is wired in core.",
        ..integration(
            "mistral",
            "Mistral",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.mistral.ai/v1",
            PriceSource::RateSheet(&["mistral"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "OpenAI-compatible chat completions; DeepSeek 1-100 reasoning dialect is supported by the shared router.",
        ..integration(
            "deepseek",
            "DeepSeek",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.deepseek.com/v1",
            PriceSource::RateSheet(&["deepseek"]),
        )
    },
];
