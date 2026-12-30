//! Subscription sign-ins, provider-owned coding CLI runtimes and third-party
//! proxies. Prohibited, restricted and third-party routes are labelled instead
//! of being presented as official API access.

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

const CHATGPT_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::OAuth,
        "Sign in with ChatGPT",
        AuthStatus::Partial,
        BillingMode::Subscription,
        "OpenAI eligibility is checked at sign-in; Hutch can list models and test a reply but cannot run tasks on a plan yet.",
    )
    .with_alternative("OpenAI Platform API key for tasks"),
    AuthRoute::new(
        AuthKind::CliSession,
        "Codex CLI login",
        AuthStatus::Restricted,
        BillingMode::Subscription,
        "Native Codex owns its own login and token file; Hutch never reads ~/.codex/auth.json, and the native Codex runtime is not enabled for router turns.",
    )
    .with_alternative("OpenAI Platform API key"),
];

const CLAUDE_PROHIBITED: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::OAuth,
    "Claude.ai plan sign-in",
    AuthStatus::Prohibited,
    BillingMode::Subscription,
    crate::subscription::catalog::CLAUDE_REASON,
)
.with_alternative("Anthropic API key or provider-owned Claude CLI login")];

const CLAUDE_CLI_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::CliSession,
    "Claude CLI session",
    AuthStatus::Supported,
    BillingMode::Subscription,
    "Claude CLI owns its authentication session on this host; Hutch never reads, copies, refreshes or forwards its private tokens.",
)];

const CLAUDE_MAX_PROXY_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::ApiKey,
    "Community proxy endpoint",
    AuthStatus::Restricted,
    BillingMode::ThirdParty,
    "claude-max-api-proxy is a community npm package wrapping `claude -p`, not an Anthropic API or official integration; Anthropic has blocked subscription usage outside Claude Code before.",
)
.with_alternative("Anthropic API key (recommended) or the provider-owned Claude CLI login")];

const GEMINI_CLI_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::CliSession,
    "Google consumer CLI OAuth",
    AuthStatus::Unavailable,
    BillingMode::Subscription,
    "Consumer Gemini CLI OAuth is not implemented: current Google terms and supported authorization methods must be verified first, and gemini_cli is retired upstream.",
)
.with_alternative("Gemini API key or Google Vertex ADC")];

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        aliases: &["openai-codex", "codex"],
        models_shape: crate::provider::matrix::model::ModelsShape::OpenAiData,
        auth: CHATGPT_ROUTES,
        billing: BillingMode::Subscription,
        runtimes: &[RuntimeId::DirectApi, RuntimeId::Codex],
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        status: IntegrationStatus::Partial,
        notes: "ChatGPT/Codex subscription accounts stay separate from OpenAI API-key billing; existing PKCE sign-in remains check-only and cannot run tasks yet.",
        ..integration(
            "chatgpt",
            "ChatGPT",
            IntegrationGroup::Subscription,
            ProviderKind::OpenAi,
            ProviderProtocol::OpenAiResponses,
            "https://api.openai.com/v1",
            PriceSource::RateSheet(&["openai"]),
        )
    },
    ProviderIntegration {
        aliases: &["claude-plan"],
        auth: CLAUDE_PROHIBITED,
        billing: BillingMode::Subscription,
        runtimes: &[],
        capabilities: &[],
        status: IntegrationStatus::Restricted,
        prohibition: Some(crate::subscription::catalog::CLAUDE_REASON),
        notes: "Claude.ai plan sign-in stays prohibited; use the Anthropic API key provider or a provider-owned Claude CLI session.",
        ..integration(
            "claude",
            "Claude",
            IntegrationGroup::Subscription,
            ProviderKind::Anthropic,
            ProviderProtocol::AnthropicMessages,
            "https://api.anthropic.com/v1",
            PriceSource::RateSheet(&["anthropic"]),
        )
    },
    ProviderIntegration {
        aliases: &["claude-code"],
        api_base: None,
        models_shape: crate::provider::matrix::model::ModelsShape::None,
        auth: CLAUDE_CLI_ROUTES,
        billing: BillingMode::Subscription,
        runtimes: &[RuntimeId::NativeCli],
        capabilities: WIRE_CLI,
        status: IntegrationStatus::Partial,
        notes: "Provider-owned Claude CLI runtime; the bounded CLI policy exists but CLI turns are not dispatched by the router yet. Claude owns the login session.",
        ..integration(
            "claude-cli",
            "Claude CLI",
            IntegrationGroup::CodingRuntime,
            ProviderKind::Anthropic,
            ProviderProtocol::NativeCli,
            "",
            PriceSource::Pinned,
        )
    },
    ProviderIntegration {
        aliases: &["claude-max-api-proxy"],
        auth: CLAUDE_MAX_PROXY_ROUTES,
        billing: BillingMode::ThirdParty,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        status: IntegrationStatus::Restricted,
        notes: "Separate third-party community proxy, not an official Anthropic route. Loopback only; no subscription bypass, cookie theft or token extraction.",
        ..integration(
            "claude-max-proxy",
            "Claude Max API proxy",
            IntegrationGroup::ThirdPartyProxy,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "http://127.0.0.1:3456/v1",
            PriceSource::ModelsApi,
        )
    },
    ProviderIntegration {
        aliases: &["google-cli"],
        api_base: None,
        models_shape: crate::provider::matrix::model::ModelsShape::None,
        auth: GEMINI_CLI_ROUTES,
        billing: BillingMode::Subscription,
        runtimes: &[RuntimeId::NativeCli],
        capabilities: &[],
        status: IntegrationStatus::Deprecated,
        notes: "Retired upstream gemini_cli runtime; no consumer OAuth is implemented without verified current Google terms.",
        ..integration(
            "gemini-cli",
            "Gemini CLI",
            IntegrationGroup::CodingRuntime,
            ProviderKind::Other,
            ProviderProtocol::NativeCli,
            "",
            PriceSource::Pinned,
        )
    },
];

// CapabilityName is used for WIRE_* in this module.
const _: CapabilityName = CapabilityName::TextGeneration;
