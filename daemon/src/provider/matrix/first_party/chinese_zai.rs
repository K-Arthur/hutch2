//! China-region and global first-party model providers with regional endpoints
//! and plan-specific authentication surfaces.

use crate::provider::auth::AuthKind;
use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    AuthRoute, AuthStatus, BillingMode, EndpointVariant, IntegrationGroup, PriceSource,
    ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::types::ProviderKind;

const ZAI_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Z.AI general API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "General Z.AI API endpoint with Bearer auth; use the general endpoint, not the coding endpoint.",
    ),
    AuthRoute::new(
        AuthKind::PlanKey,
        "Z.AI Coding Plan key",
        AuthStatus::Partial,
        BillingMode::PlanAllowance,
        "Coding Plan has its own endpoint and allowance and is restricted to named coding tools; Hutch exposes it as a separate account route.",
    )
    .with_alternative("Z.AI general API key"),
];

pub const ENTRIES: &[ProviderIntegration] = &[ProviderIntegration {
    aliases: &["glm", "zhipu", "z.ai", "bigmodel"],
    auth: ZAI_ROUTES,
    capabilities: WIRE_OPENAI,
    not_wired: &[
        CapabilityName::ImageGeneration,
        CapabilityName::VideoGeneration,
        CapabilityName::WebSearch,
    ],
    endpoints: &[
        EndpointVariant::new(
            "general-global",
            "General (global)",
            "https://api.z.ai/api/paas/v4",
            None,
            "General API endpoint with a general API key.",
        ),
        EndpointVariant::new(
            "general-cn",
            "General (China)",
            "https://open.bigmodel.cn/api/paas/v4",
            Some("cn"),
            "China general API endpoint.",
        ),
        EndpointVariant::new(
            "coding-global",
            "Coding Plan (global)",
            "https://api.z.ai/api/coding/paas/v4",
            None,
            "Coding Plan endpoint; separate key and allowance.",
        ),
        EndpointVariant::new(
            "coding-cn",
            "Coding Plan (China)",
            "https://open.bigmodel.cn/api/coding/paas/v4",
            Some("cn"),
            "China Coding Plan endpoint.",
        ),
    ],
    notes: "GLM is the model family under the canonical zai provider; general API and Coding Plan are distinct endpoints and account routes.",
    ..integration(
        "zai",
        "Z.AI",
        IntegrationGroup::FirstParty,
        ProviderKind::Other,
        ProviderProtocol::OpenAiCompatible,
        "https://api.z.ai/api/paas/v4",
        PriceSource::RateSheet(&["zai", "zhipuai"]),
    )
}];
