//! Hosted inference vendors, unified gateways and cloud-hosted model endpoints.

use crate::provider::auth::AuthKind;
use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    AuthRoute, AuthStatus, BillingMode, IntegrationGroup, IntegrationStatus, PriceSource,
    ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::types::ProviderKind;

pub(super) const CLOUDFLARE_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::ApiKey,
    "Cloudflare AI Gateway provider key",
    AuthStatus::Unverified,
    BillingMode::Gateway,
    "Uses the upstream provider key plus the account_id/gateway_id path and optional cf-aig-authorization header; path configuration is not wired in setup.",
)];

pub(super) const CHUTES_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Chutes API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Chutes API key; model prices come from the provider catalog and a missing price is never treated as free.",
    ),
    AuthRoute::new(
        AuthKind::OAuth,
        "Chutes browser OAuth",
        AuthStatus::Unverified,
        BillingMode::Subscription,
        "Browser OAuth needs a registered OAuth client and redirect app; Hutch does not reuse upstream client ids or tokens.",
    )
    .with_alternative("Chutes API key"),
];

pub(super) const LITELLM_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::ApiKey,
    "LiteLLM virtual key",
    AuthStatus::Supported,
    BillingMode::Gateway,
    "Virtual key for the local or operator-hosted proxy; custom base URL is required for non-default deployments.",
)];

pub(super) const BYTEPLUS_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "BytePlus ModelArk key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "BytePlus international ModelArk key; general and coding endpoints are separate.",
    ),
    AuthRoute::new(
        AuthKind::PlanKey,
        "BytePlus coding plan",
        AuthStatus::Partial,
        BillingMode::PlanAllowance,
        "Separate coding endpoint and allowance; plan verification uses the shared provider-key path.",
    )
    .with_alternative("BytePlus ModelArk key"),
];

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        default_model: Some("deepseek/deepseek-v4.1-flash-1214"),
        auth: API_KEY,
        capabilities: &[
            CapabilityName::TextGeneration,
            CapabilityName::Streaming,
            CapabilityName::Tools,
            CapabilityName::Reasoning,
            CapabilityName::StructuredOutput,
            CapabilityName::ImageInput,
            CapabilityName::WebSearch,
        ],
        not_wired: NOT_WIRED_MEDIA,
        notes: "Existing endpoint-price comparison and ZDR routing stay in place; ZDR covers inference routing only, never plugins or web search.",
        ..integration(
            "openrouter",
            "OpenRouter",
            IntegrationGroup::Gateway,
            ProviderKind::OpenRouter,
            ProviderProtocol::OpenAiCompatible,
            "https://openrouter.ai/api/v1",
            PriceSource::OpenRouter,
        )
    },
    ProviderIntegration {
        aliases: &["cloudflare"],
        compatible_of: Some("anthropic"),
        auth: CLOUDFLARE_ROUTES,
        capabilities: WIRE_ANTHROPIC,
        not_wired: NOT_WIRED_MEDIA,
        status: IntegrationStatus::Unverified,
        notes: "Anthropic Messages through a Cloudflare AI Gateway path; account/gateway ids and cf-aig-authorization are required and not wired yet.",
        ..integration(
            "cloudflare-ai-gateway",
            "Cloudflare AI Gateway",
            IntegrationGroup::Gateway,
            ProviderKind::Other,
            ProviderProtocol::AnthropicCompatible,
            "https://gateway.ai.cloudflare.com/v1",
            PriceSource::RateSheet(&["cloudflare-ai-gateway"]),
        )
    },
    ProviderIntegration {
        aliases: &["vercel-ai-gateway", "ai-gateway"],
        models_url: Some("https://ai-gateway.vercel.sh/v1/models"),
        compatible_of: Some("anthropic"),
        auth: API_KEY,
        capabilities: WIRE_ANTHROPIC,
        not_wired: NOT_WIRED_MEDIA,
        status: IntegrationStatus::Partial,
        notes: "Vercel AI Gateway Anthropic Messages-compatible endpoint; one API key routes to upstream models and model ids keep their upstream prefix.",
        ..integration(
            "vercel",
            "Vercel AI Gateway",
            IntegrationGroup::Gateway,
            ProviderKind::Other,
            ProviderProtocol::AnthropicCompatible,
            "https://ai-gateway.vercel.sh/v1",
            PriceSource::RateSheet(&["vercel"]),
        )
    },
    ProviderIntegration {
        aliases: &["claw-router"],
        models_url: Some("https://clawrouter.openclaw.ai/v1/catalog"),
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: &[CapabilityName::Embeddings, CapabilityName::WebSearch],
        status: IntegrationStatus::Partial,
        notes: "Credential-scoped catalog (/v1/catalog) and monthly quota (/v1/usage); catalog shape and quota reporting are not mapped yet.",
        ..integration(
            "clawrouter",
            "ClawRouter",
            IntegrationGroup::Gateway,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://clawrouter.openclaw.ai/v1",
            PriceSource::ModelsApi,
        )
    },
    ProviderIntegration {
        auth: LITELLM_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        status: IntegrationStatus::Partial,
        notes: "Self-hosted LiteLLM proxy; default loopback URL, custom base URL required for remote deployments, pricing/limits proxy-dependent.",
        ..integration(
            "litellm",
            "LiteLLM",
            IntegrationGroup::Gateway,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "http://localhost:4000/v1",
            PriceSource::ModelsApi,
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::Transcription,
            CapabilityName::SpeechSynthesis,
            CapabilityName::WebSearch,
        ],
        notes: "OpenAI-compatible Groq endpoint; Whisper transcription is not wired in core.",
        ..integration(
            "groq",
            "Groq",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.groq.com/openai/v1",
            PriceSource::RateSheet(&["groq"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "OpenAI-compatible Cerebras inference endpoint.",
        ..integration(
            "cerebras",
            "Cerebras",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.cerebras.ai/v1",
            PriceSource::RateSheet(&["cerebras"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "OpenAI-compatible Together AI endpoint; live model context catalog is probed.",
        ..integration(
            "together",
            "Together AI",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.together.xyz/v1",
            PriceSource::RateSheet(&["togetherai"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "OpenAI-compatible Fireworks inference endpoint.",
        ..integration(
            "fireworks",
            "Fireworks AI",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.fireworks.ai/inference/v1",
            PriceSource::RateSheet(&["fireworks-ai"]),
        )
    },
];
