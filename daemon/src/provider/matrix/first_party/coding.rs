//! Coding-focused hosted catalog entries: OpenCode Zen/Go and Kimi Coding.

use crate::provider::auth::AuthKind;
use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    AuthRoute, AuthStatus, BillingMode, IntegrationGroup, IntegrationStatus, PriceSource,
    ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::runtime::RuntimeId;
use crate::provider::types::ProviderKind;

const OPENCODE_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "OpenCode API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "OpenCode API key for the Zen pay-as-you-go catalog; separate from the Go subscription.",
    ),
    AuthRoute::new(
        AuthKind::OAuth,
        "OpenCode Console browser sign-in",
        AuthStatus::Unverified,
        BillingMode::Subscription,
        "Browser sign-in is documented upstream, but Hutch has no registered OAuth client and never copies OpenCode client ids; not implemented.",
    )
    .with_alternative("OpenCode API key"),
    AuthRoute::new(
        AuthKind::CliSession,
        "OpenCode ACP CLI session",
        AuthStatus::Supported,
        BillingMode::Subscription,
        "The OpenCode CLI owns its own login; Hutch sends no provider secrets to it and calls it over ACP.",
    ),
];

const OPENCODE_GO_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::PlanKey,
        "OpenCode Go plan key",
        AuthStatus::Supported,
        BillingMode::PlanAllowance,
        "Separate paid Go subscription; verified against the plan before storage and never unlimited usage.",
    ),
    AuthRoute::new(
        AuthKind::OAuth,
        "OpenCode Go browser sign-in",
        AuthStatus::Unverified,
        BillingMode::Subscription,
        "Separate workspace sign-in is documented upstream, but Hutch has no registered OAuth client; not implemented.",
    )
    .with_alternative("OpenCode Go plan key"),
];

const KIMI_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::ApiKey,
    "Kimi Coding membership key",
    AuthStatus::Supported,
    BillingMode::Subscription,
    "Separate Kimi Coding key and endpoint from Moonshot; membership quota applies and is not unlimited.",
)];

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        aliases: &["opencode-zen"],
        session_header: None,
        auth: OPENCODE_ROUTES,
        runtimes: &[RuntimeId::DirectApi, RuntimeId::OpenCodeAcp],
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "Curated multi-model Zen catalog (pay-as-you-go) with ACP coding runtime; distinct from the separate OpenCode Go subscription.",
        ..integration(
            "opencode",
            "OpenCode Zen",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://opencode.ai/zen/v1",
            PriceSource::RateSheet(&["opencode"]),
        )
    },
    ProviderIntegration {
        models_url: Some("https://opencode.ai/inference/go/v1/models"),
        session_header: Some("x-opencode-session"),
        plan: true,
        billing: BillingMode::PlanAllowance,
        auth: OPENCODE_GO_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "Separate Go subscription and catalog; Zen keys do not include Go access and Go allowance is tracked separately.",
        ..integration(
            "opencode-go",
            "OpenCode Go",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://opencode.ai/inference/go/openai/v1",
            PriceSource::ModelsApi,
        )
    },
    ProviderIntegration {
        session_header: Some("CommandCode-Session-Id"),
        plan: true,
        billing: BillingMode::PlanAllowance,
        auth: PLAN_KEY_ONLY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "Plan key verified against Command Code; Claude models are refused because the provider serves them only on /messages, which this route does not speak.",
        ..integration(
            "commandcode",
            "Command Code",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.commandcode.ai/provider/v1",
            PriceSource::RateSheet(COMMANDCODE_VENDORS),
        )
    },
    ProviderIntegration {
        aliases: &["kimi-coding", "kimi-code", "kimi-coding-plan"],
        auth: KIMI_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::WebSearch,
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::SpeechSynthesis,
        ],
        status: IntegrationStatus::Partial,
        notes: "Separately identifiable Kimi Coding endpoint and key; membership limits apply. Review current Kimi Code terms before production use.",
        ..integration(
            "kimi",
            "Kimi Coding",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.kimi.com/coding/v1",
            PriceSource::RateSheet(&["moonshotai"]),
        )
    },
];
