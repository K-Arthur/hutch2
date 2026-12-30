//! Hosted inference vendors, unified gateways and cloud-hosted model endpoints.

use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    EndpointVariant, IntegrationGroup, IntegrationStatus, ModelsShape, PriceSource,
    ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::types::ProviderKind;

use super::gateways::*;

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "OpenAI-compatible NVIDIA NIM endpoint with live model catalog.",
        ..integration(
            "nvidia",
            "NVIDIA NIM",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://integrate.api.nvidia.com/v1",
            PriceSource::RateSheet(&["nvidia"]),
        )
    },
    ProviderIntegration {
        aliases: &["hf"],
        auth: API_KEY_TOKEN,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "Hugging Face router with an OpenAI-compatible endpoint and model listing at /v1/models.",
        ..integration(
            "huggingface",
            "Hugging Face",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://router.huggingface.co/v1",
            PriceSource::RateSheet(&["huggingface"]),
        )
    },
    ProviderIntegration {
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "DeepInfra OpenAI-compatible endpoint at /v1/openai.",
        ..integration(
            "deepinfra",
            "DeepInfra",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.deepinfra.com/v1/openai",
            PriceSource::RateSheet(&["deepinfra"]),
        )
    },
    ProviderIntegration {
        auth: CHUTES_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        status: IntegrationStatus::Partial,
        notes: "OpenAI-compatible Chutes endpoint; catalog prices are parsed from the provider's own model list where present.",
        ..integration(
            "chutes",
            "Chutes",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://llm.chutes.ai/v1",
            PriceSource::ModelsApi,
        )
    },
    ProviderIntegration {
        aliases: &["novita-ai", "novitaai"],
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "Novita AI OpenAI-compatible endpoint at /openai/v1.",
        ..integration(
            "novita",
            "Novita AI",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.novita.ai/openai/v1",
            PriceSource::RateSheet(&["novita-ai"]),
        )
    },
    ProviderIntegration {
        aliases: &["kilo"],
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        status: IntegrationStatus::Partial,
        notes: "Kilo Gateway OpenAI-compatible endpoint; X-KILOCODE-FEATURE header and smart-routing aliases are not applied by the shared adapter.",
        ..integration(
            "kilocode",
            "Kilocode",
            IntegrationGroup::Gateway,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.kilo.ai/api/gateway",
            PriceSource::RateSheet(&["kilo"]),
        )
    },
    ProviderIntegration {
        aliases: &["byteplus-modelark"],
        auth: BYTEPLUS_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::VideoGeneration,
            CapabilityName::ImageGeneration,
            CapabilityName::SpeechSynthesis,
        ],
        endpoints: &[
            EndpointVariant::new(
                "general",
                "ModelArk international",
                "https://ark.ap-southeast.bytepluses.com/api/v3",
                None,
                "BytePlus international general endpoint.",
            ),
            EndpointVariant::new(
                "coding",
                "ModelArk coding",
                "https://ark.ap-southeast.bytepluses.com/api/coding/v3",
                None,
                "BytePlus coding endpoint with a matching plan key.",
            ),
        ],
        status: IntegrationStatus::Partial,
        notes: "BytePlus ModelArk general and coding endpoints; Seedance video generation is not wired in core.",
        ..integration(
            "byteplus",
            "BytePlus",
            IntegrationGroup::EnterpriseCloud,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://ark.ap-southeast.bytepluses.com/api/v3",
            PriceSource::RateSheet(&["byteplus", "bytedance"]),
        )
    },
    ProviderIntegration {
        aliases: &["ollama_cloud"],
        models_url: Some("https://ollama.com/api/tags"),
        models_shape: ModelsShape::OllamaTags,
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        status: IntegrationStatus::Partial,
        notes: "Hosted Ollama Cloud requires an API key and publishes models at /api/tags; the shared OpenAI-compatible /v1 route is used and unknown per-token pricing fails closed.",
        ..integration(
            "ollama-cloud",
            "Ollama Cloud",
            IntegrationGroup::HostedInference,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://ollama.com/v1",
            PriceSource::RateSheet(&["ollama"]),
        )
    },
];
