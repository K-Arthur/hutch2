//! First-party model providers with Western headquarters or global APIs.

use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    IntegrationGroup, PriceSource, ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::types::ProviderKind;

use super::western::*;

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        api_base: Some("https://api.githubcopilot.com"),
        auth: COPILOT_ROUTES,
        capabilities: &[],
        not_wired: NOT_WIRED_MEDIA,
        status: crate::provider::matrix::model::IntegrationStatus::Restricted,
        notes: "GitHub Copilot needs GitHub device OAuth plus the copilot_internal token exchange and editor headers; not wired pending terms/security review.",
        ..integration(
            "github-copilot",
            "GitHub Copilot",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiChatCompletions,
            "https://api.githubcopilot.com",
            PriceSource::RateSheet(&["github-copilot"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "OpenAI-compatible compatibility endpoint; rerank/embeddings adapters are not wired.",
        ..integration(
            "cohere",
            "Cohere",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.cohere.ai/compatibility/v1",
            PriceSource::RateSheet(&["cohere"]),
        )
    },
    ProviderIntegration {
        compatible_of: Some("anthropic"),
        auth: API_KEY,
        capabilities: WIRE_ANTHROPIC,
        not_wired: NOT_WIRED_MEDIA,
        notes: "Anthropic Messages-compatible endpoint, not official Anthropic; base includes /v1.",
        ..integration(
            "synthetic",
            "Synthetic",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::AnthropicCompatible,
            "https://api.synthetic.new/anthropic/v1",
            PriceSource::RateSheet(&["synthetic"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI_NO_IMAGE,
        not_wired: NOT_WIRED_MEDIA,
        notes: "OpenAI-compatible endpoint; native tool use is not guaranteed, so the shared router falls back to serialized/structured tools.",
        ..integration(
            "venice",
            "Venice AI",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.venice.ai/api/v1",
            PriceSource::RateSheet(&["venice"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        status: crate::provider::matrix::model::IntegrationStatus::Partial,
        notes: "OpenAI-compatible endpoint at /api/v1; pricing depends on live rate-sheet availability and is never guessed.",
        ..integration(
            "arcee",
            "Arcee AI",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.arcee.ai/api/v1",
            PriceSource::RateSheet(&["arcee", "arcee-ai"]),
        )
    },
    ProviderIntegration {
        api_base: Some("https://www.vydra.ai/api/v1"),
        aliases: &[],
        auth: VYDRA_ROUTES,
        capabilities: &[],
        not_wired: &[
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::SpeechSynthesis,
        ],
        status: crate::provider::matrix::model::IntegrationStatus::Unsupported,
        notes: "Vydra is a media-generation provider (image/video/speech); no chat model API or native media adapter is wired.",
        ..integration(
            "vydra",
            "Vydra",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://www.vydra.ai/api/v1",
            PriceSource::ModelsApi,
        )
    },
    ProviderIntegration {
        aliases: &["gmi-cloud", "gmicloud"],
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        status: crate::provider::matrix::model::IntegrationStatus::Partial,
        notes: "OpenAI-compatible multi-vendor gateway; pricing requires a live rate-sheet match.",
        ..integration(
            "gmi",
            "GMI Cloud",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.gmi-serving.com/v1",
            PriceSource::RateSheet(&["gmi", "gmicloud"]),
        )
    },
];
