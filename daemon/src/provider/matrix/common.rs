//! Shared authentication-route and capability constants for the provider
//! integration matrix.

use crate::provider::auth::AuthKind;
use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::model::{AuthRoute, AuthStatus, BillingMode};

const fn api_key_route(note: &'static str) -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        note,
    )
}

const fn plan_key_route(label: &'static str, status: AuthStatus, note: &'static str) -> AuthRoute {
    AuthRoute::new(
        AuthKind::PlanKey,
        label,
        status,
        BillingMode::PlanAllowance,
        note,
    )
}

pub const API_KEY: &[AuthRoute] = &[api_key_route(
    "Provider-issued API key stored in the OS keychain; metered per token by the provider.",
)];

pub const API_KEY_TOKEN: &[AuthRoute] = &[api_key_route(
    "Provider-issued API token stored in the OS keychain; metered per token by the provider.",
)];

pub const API_KEY_AND_PLAN: &[AuthRoute] = &[
    api_key_route("Pay-as-you-go API key; separate billing from any plan key."),
    plan_key_route(
        "Coding plan key",
        AuthStatus::Partial,
        "Plan allowance is tracked separately from API-key spend and can hit its own quota.",
    ),
];

pub const PLAN_KEY_ONLY: &[AuthRoute] = &[plan_key_route(
    "Plan key",
    AuthStatus::Supported,
    "Plan allowance is checked against the plan before storage; it is never unlimited usage.",
)];

pub const LOCAL_NONE: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::None,
    "No authentication",
    AuthStatus::Supported,
    BillingMode::Local,
    "Local loopback endpoint; no credential leaves the machine.",
)];

/// Vendors whose list price a no-markup reseller passes through, in lookup order.
pub const COMMANDCODE_VENDORS: &[&str] = &[
    "commandcode",
    "anthropic",
    "openai",
    "google",
    "xai",
    "deepseek",
    "moonshotai",
    "zai",
    "minimax",
    "alibaba",
    "mistral",
];

pub const WIRE_OPENAI: &[CapabilityName] = &[
    CapabilityName::TextGeneration,
    CapabilityName::Streaming,
    CapabilityName::Tools,
    CapabilityName::Reasoning,
    CapabilityName::StructuredOutput,
    CapabilityName::ImageInput,
];

pub const WIRE_OPENAI_NO_IMAGE: &[CapabilityName] = &[
    CapabilityName::TextGeneration,
    CapabilityName::Streaming,
    CapabilityName::Tools,
    CapabilityName::Reasoning,
    CapabilityName::StructuredOutput,
];

pub const WIRE_ANTHROPIC: &[CapabilityName] = &[
    CapabilityName::TextGeneration,
    CapabilityName::Tools,
    CapabilityName::Reasoning,
    CapabilityName::ImageInput,
];

pub const WIRE_GEMINI: &[CapabilityName] = &[
    CapabilityName::TextGeneration,
    CapabilityName::Tools,
    CapabilityName::Reasoning,
    CapabilityName::ImageInput,
];

pub const WIRE_LOCAL: &[CapabilityName] = &[
    CapabilityName::TextGeneration,
    CapabilityName::Tools,
    CapabilityName::ImageInput,
];

pub const WIRE_CLI: &[CapabilityName] = &[
    CapabilityName::TextGeneration,
    CapabilityName::Streaming,
    CapabilityName::Tools,
    CapabilityName::ImageInput,
];

pub const NOT_WIRED_MEDIA: &[CapabilityName] = &[
    CapabilityName::ImageGeneration,
    CapabilityName::VideoGeneration,
    CapabilityName::SpeechSynthesis,
    CapabilityName::Transcription,
    CapabilityName::MusicGeneration,
    CapabilityName::RealtimeVoice,
];

pub const NOT_WIRED_SEARCH: &[CapabilityName] = &[CapabilityName::WebSearch];

pub const NOT_WIRED_EMBED: &[CapabilityName] =
    &[CapabilityName::Embeddings, CapabilityName::Reranking];
