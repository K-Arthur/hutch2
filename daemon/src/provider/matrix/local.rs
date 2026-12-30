//! Local and self-hosted inference servers. Every default endpoint is loopback
//! HTTP; custom endpoints use the SSRF guard in `provider::network`.

use crate::provider::auth::AuthKind;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    AuthRoute, AuthStatus, BillingMode, IntegrationGroup, ModelsShape, PriceSource,
    ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::runtime::RuntimeId;
use crate::provider::types::ProviderKind;

const CUSTOM_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::None,
        "No authentication",
        AuthStatus::Supported,
        BillingMode::Local,
        "Loopback endpoint with no key; suitable for self-hosted servers on the same machine.",
    ),
    AuthRoute::new(
        AuthKind::ApiKey,
        "Optional bearer key",
        AuthStatus::Partial,
        BillingMode::Local,
        "Custom endpoints may require a bearer token; the custom local setup flow does not collect one yet.",
    ),
];

const LOCAL_RUNTIMES: &[RuntimeId] = &[RuntimeId::DirectApi, RuntimeId::LocalOpenAiCompatible];

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        models_url: Some("http://127.0.0.1:11434/api/tags"),
        models_shape: ModelsShape::OllamaTags,
        auth: LOCAL_NONE,
        local: true,
        billing: BillingMode::Local,
        runtimes: LOCAL_RUNTIMES,
        capabilities: WIRE_LOCAL,
        notes: "Ollama native /api/tags discovery with the OpenAI-compatible /v1 chat route; only loopback endpoints are accepted by setup.",
        ..integration(
            "ollama",
            "Ollama",
            IntegrationGroup::Local,
            ProviderKind::Ollama,
            ProviderProtocol::OllamaNative,
            "http://127.0.0.1:11434/v1",
            PriceSource::Pinned,
        )
    },
    ProviderIntegration {
        models_url: Some("http://127.0.0.1:1234/api/v0/models"),
        models_shape: ModelsShape::LmStudio,
        auth: LOCAL_NONE,
        local: true,
        billing: BillingMode::Local,
        runtimes: LOCAL_RUNTIMES,
        capabilities: WIRE_LOCAL,
        notes: "LM Studio native /api/v0/models probe with /v1 chat; tools and vision depend on the live model metadata.",
        ..integration(
            "lmstudio",
            "LM Studio",
            IntegrationGroup::Local,
            ProviderKind::LmStudio,
            ProviderProtocol::LmStudioNative,
            "http://127.0.0.1:1234/v1",
            PriceSource::Pinned,
        )
    },
    ProviderIntegration {
        auth: LOCAL_NONE,
        local: true,
        billing: BillingMode::Local,
        runtimes: LOCAL_RUNTIMES,
        capabilities: WIRE_LOCAL,
        notes: "vLLM OpenAI-compatible server; probed at /v1/models before any model is selected. Optional server API keys are not collected yet.",
        ..integration(
            "vllm",
            "vLLM",
            IntegrationGroup::Local,
            ProviderKind::Local,
            ProviderProtocol::OpenAiCompatible,
            "http://127.0.0.1:8000/v1",
            PriceSource::Pinned,
        )
    },
    ProviderIntegration {
        auth: LOCAL_NONE,
        local: true,
        billing: BillingMode::Local,
        runtimes: LOCAL_RUNTIMES,
        capabilities: WIRE_LOCAL,
        notes: "SGLang OpenAI-compatible server; probed at /v1/models before any model is selected.",
        ..integration(
            "sglang",
            "SGLang",
            IntegrationGroup::Local,
            ProviderKind::Local,
            ProviderProtocol::OpenAiCompatible,
            "http://127.0.0.1:30000/v1",
            PriceSource::Pinned,
        )
    },
    ProviderIntegration {
        aliases: &["ds4-server"],
        auth: LOCAL_NONE,
        local: true,
        billing: BillingMode::Local,
        runtimes: LOCAL_RUNTIMES,
        capabilities: WIRE_LOCAL,
        notes: "Verified identity: antirez/ds4 local DeepSeek V4 Flash OpenAI-compatible server on 127.0.0.1:18000/v1 with tool calls and DeepSeek thinking; live model ids are kept exactly.",
        ..integration(
            "ds4",
            "ds4 (local DeepSeek V4)",
            IntegrationGroup::Local,
            ProviderKind::Local,
            ProviderProtocol::OpenAiCompatible,
            "http://127.0.0.1:18000/v1",
            PriceSource::Pinned,
        )
    },
    ProviderIntegration {
        aliases: &["openai-compatible", "custom-openai-compatible"],
        models_shape: ModelsShape::OpenAiData,
        auth: CUSTOM_ROUTES,
        local: true,
        billing: BillingMode::Local,
        runtimes: LOCAL_RUNTIMES,
        capabilities: WIRE_LOCAL,
        status: crate::provider::matrix::model::IntegrationStatus::Partial,
        notes: "Operator-supplied OpenAI-compatible endpoint. Local HTTP is loopback-only; remote HTTPS endpoints go through DNS/IP/redirect SSRF checks and live /models discovery.",
        ..integration(
            "custom",
            "Custom OpenAI-compatible endpoint",
            IntegrationGroup::Local,
            ProviderKind::Local,
            ProviderProtocol::OpenAiCompatible,
            "http://127.0.0.1:8080/v1",
            PriceSource::Pinned,
        )
    },
];
