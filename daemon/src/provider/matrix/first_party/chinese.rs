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

const MINIMAX_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "MiniMax API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Regional API key; international and China hosts are distinct endpoints.",
    ),
    AuthRoute::new(
        AuthKind::OAuth,
        "MiniMax Coding Plan OAuth",
        AuthStatus::Unverified,
        BillingMode::Subscription,
        "Portal OAuth is documented upstream but Hutch has no registered OAuth client and does not read ambient portal credentials.",
    )
    .with_alternative("MiniMax API key"),
    AuthRoute::new(
        AuthKind::PlanKey,
        "MiniMax Coding Plan key",
        AuthStatus::Unverified,
        BillingMode::PlanAllowance,
        "Separate Coding Plan key verification is not enabled; a Coding Plan allowance is not unlimited usage.",
    )
    .with_alternative("MiniMax API key"),
];

const QWEN_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Qwen Cloud API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Standard pay-as-you-go DashScope key; choose the region endpoint that matches the key.",
    ),
    AuthRoute::new(
        AuthKind::PlanKey,
        "Qwen Coding Plan key",
        AuthStatus::Partial,
        BillingMode::PlanAllowance,
        "Separate Coding Plan endpoint and allowance; the plan-only verification adapter is not enabled, so use the standard route or wait for the plan verification slice.",
    )
    .with_alternative("Qwen Cloud API key"),
    AuthRoute::new(
        AuthKind::OAuth,
        "Qwen Portal token",
        AuthStatus::Unverified,
        BillingMode::Subscription,
        "Portal/OAuth token refresh is not implemented; Hutch never reads ~/.qwen/oauth_creds.json or copies upstream client ids.",
    )
    .with_alternative("Qwen Cloud API key"),
];

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        aliases: &["minimax-portal", "minimax-intl", "minimax-cn"],
        auth: MINIMAX_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::WebSearch,
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::SpeechSynthesis,
            CapabilityName::MusicGeneration,
        ],
        endpoints: &[
            EndpointVariant::new(
                "intl",
                "International",
                "https://api.minimax.io/v1",
                None,
                "Default international OpenAI-compatible host.",
            ),
            EndpointVariant::new(
                "cn",
                "China",
                "https://api.minimaxi.com/v1",
                Some("cn"),
                "China OpenAI-compatible host.",
            ),
        ],
        notes: "General API key plus unverified Coding Plan portal OAuth; Anthropic-compatible /anthropic is available upstream but this adapter uses the shared OpenAI-compatible wire.",
        ..integration(
            "minimax",
            "MiniMax",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.minimax.io/v1",
            PriceSource::RateSheet(&["minimax"]),
        )
    },
    ProviderIntegration {
        aliases: &["moonshot-ai"],
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        endpoints: &[
            EndpointVariant::new(
                "intl",
                "International",
                "https://api.moonshot.ai/v1",
                None,
                "Default international endpoint.",
            ),
            EndpointVariant::new(
                "cn",
                "China",
                "https://api.moonshot.cn/v1",
                Some("cn"),
                "China endpoint with a separate account region.",
            ),
        ],
        notes: "Moonshot general models only; Kimi Coding is a separate provider id, key and endpoint.",
        ..integration(
            "moonshot",
            "Moonshot AI (Kimi)",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.moonshot.ai/v1",
            PriceSource::RateSheet(&["moonshotai"]),
        )
    },
    ProviderIntegration {
        aliases: &["dashscope", "qwen-cloud"],
        auth: QWEN_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::VideoInput,
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::WebSearch,
        ],
        endpoints: &[
            EndpointVariant::new(
                "intl",
                "International standard",
                "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
                None,
                "Standard pay-as-you-go endpoint.",
            ),
            EndpointVariant::new(
                "cn",
                "China standard",
                "https://dashscope.aliyuncs.com/compatible-mode/v1",
                Some("cn"),
                "China standard endpoint.",
            ),
            EndpointVariant::new(
                "coding-intl",
                "Global Coding Plan",
                "https://coding-intl.dashscope.aliyuncs.com/v1",
                None,
                "Coding Plan endpoint; a matching Coding Plan key is required.",
            ),
        ],
        notes: "Cloud API key, Coding Plan and unverified Portal token stay separate routes with distinct billing and account profiles.",
        ..integration(
            "qwen",
            "Qwen Cloud",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
            PriceSource::RateSheet(&["alibaba"]),
        )
    },
    ProviderIntegration {
        aliases: &["model-studio", "bailian"],
        auth: API_KEY_TOKEN,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
            CapabilityName::SpeechSynthesis,
        ],
        endpoints: &[
            EndpointVariant::new(
                "intl",
                "International",
                "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
                None,
                "Model Studio international host.",
            ),
            EndpointVariant::new(
                "cn",
                "China",
                "https://dashscope.aliyuncs.com/compatible-mode/v1",
                Some("cn"),
                "Model Studio China host.",
            ),
        ],
        notes: "Alibaba Model Studio (DashScope) shares a key format with Qwen but keeps its own provider row; Wan video generation is not wired in core.",
        ..integration(
            "alibaba",
            "Alibaba Model Studio",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
            PriceSource::RateSheet(&["alibaba"]),
        )
    },
    ProviderIntegration {
        aliases: &["baidu"],
        auth: API_KEY,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        notes: "Qianfan OpenAI-compatible v2 endpoint; pricing requires a live rate-sheet match or fails closed.",
        ..integration(
            "qianfan",
            "Qianfan (Baidu)",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://qianfan.baidubce.com/v2",
            PriceSource::RateSheet(&["qianfan", "baidu"]),
        )
    },
];
