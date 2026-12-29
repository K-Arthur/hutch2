//! China-region and global first-party model providers with regional endpoints
//! and plan-specific authentication surfaces.

use crate::provider::auth::AuthKind;
use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    AuthRoute, AuthStatus, BillingMode, EndpointVariant, IntegrationGroup, IntegrationStatus,
    PriceSource, ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::types::ProviderKind;

const XIAOMI_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Xiaomi MiMo API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Pay-as-you-go key from platform.xiaomimimo.com.",
    ),
    AuthRoute::new(
        AuthKind::PlanKey,
        "Xiaomi MiMo Token Plan key",
        AuthStatus::Restricted,
        BillingMode::PlanAllowance,
        "Hutch's token-plan rule restricts MiMo Token Plan keys to OpenCode ACP until plan terms are confirmed; direct registration is not enabled.",
    )
    .with_alternative("Xiaomi MiMo pay-as-you-go API key"),
];

const VOLCENGINE_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Volcengine ModelArk key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "ModelArk / Doubao API key; general and coding endpoints are separate.",
    ),
    AuthRoute::new(
        AuthKind::PlanKey,
        "Volcengine coding plan",
        AuthStatus::Partial,
        BillingMode::PlanAllowance,
        "Coding endpoint uses a separate plan allowance; choose the coding base URL with the matching key.",
    )
    .with_alternative("Volcengine general API key"),
];

const TENCENT_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Tencent TokenHub key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "TokenHub key for hunyuan chat models; global TokenHub uses a separate host.",
    ),
    AuthRoute::new(
        AuthKind::PlanKey,
        "Tencent TokenPlan key",
        AuthStatus::Partial,
        BillingMode::PlanAllowance,
        "TokenPlan uses its own key, host and allowance; it is exposed as a separate account route.",
    )
    .with_alternative("Tencent TokenHub key"),
];

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        aliases: &["mimo"],
        auth: XIAOMI_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::SpeechSynthesis,
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
        ],
        endpoints: &[
            EndpointVariant::new(
                "payg",
                "Pay as you go",
                "https://api.xiaomimimo.com/v1",
                None,
                "Pay-as-you-go API key endpoint.",
            ),
            EndpointVariant::new(
                "token-plan-cn",
                "Token Plan (CN)",
                "https://token-plan-cn.xiaomimimo.com/v1",
                Some("cn"),
                "Restricted token-plan endpoint.",
            ),
            EndpointVariant::new(
                "token-plan-sgp",
                "Token Plan (SGP)",
                "https://token-plan-sgp.xiaomimimo.com/v1",
                Some("sgp"),
                "Restricted token-plan endpoint.",
            ),
            EndpointVariant::new(
                "token-plan-ams",
                "Token Plan (AMS)",
                "https://token-plan-ams.xiaomimimo.com/v1",
                Some("ams"),
                "Restricted token-plan endpoint.",
            ),
        ],
        notes: "Pay-as-you-go API key is supported; Token Plan keys stay restricted to OpenCode ACP under Hutch's token-plan rule.",
        ..integration(
            "xiaomi",
            "Xiaomi MiMo",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.xiaomimimo.com/v1",
            PriceSource::RateSheet(&["xiaomi"]),
        )
    },
    ProviderIntegration {
        aliases: &["stepfun-ai"],
        auth: API_KEY_AND_PLAN,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        endpoints: &[
            EndpointVariant::new(
                "cn",
                "China",
                "https://api.stepfun.com/v1",
                Some("cn"),
                "Default China endpoint.",
            ),
            EndpointVariant::new(
                "intl",
                "International",
                "https://api.stepfun.ai/v1",
                None,
                "International endpoint.",
            ),
            EndpointVariant::new(
                "plan-cn",
                "Step Plan (CN)",
                "https://api.stepfun.com/step_plan/v1",
                Some("cn"),
                "Plan endpoint with a separate allowance.",
            ),
            EndpointVariant::new(
                "plan-intl",
                "Step Plan (intl)",
                "https://api.stepfun.ai/step_plan/v1",
                None,
                "International Plan endpoint.",
            ),
        ],
        notes: "StepFun standard and Step Plan endpoints; plan key is an account-scoped allowance, not unlimited usage.",
        ..integration(
            "stepfun",
            "StepFun",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://api.stepfun.com/v1",
            PriceSource::RateSheet(&["stepfun"]),
        )
    },
    ProviderIntegration {
        aliases: &["doubao", "ark", "volcengine-ark"],
        auth: VOLCENGINE_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: &[
            CapabilityName::SpeechSynthesis,
            CapabilityName::ImageGeneration,
            CapabilityName::VideoGeneration,
        ],
        endpoints: &[
            EndpointVariant::new(
                "general",
                "ModelArk general",
                "https://ark.cn-beijing.volces.com/api/v3",
                Some("cn"),
                "General Doubao/ModelArk endpoint.",
            ),
            EndpointVariant::new(
                "coding",
                "ModelArk coding",
                "https://ark.cn-beijing.volces.com/api/coding/v3",
                Some("cn"),
                "Coding endpoint with a matching plan allowance.",
            ),
        ],
        status: IntegrationStatus::Partial,
        notes: "Volcengine/Doubao general and coding endpoints; upstream publishes a static model catalog, so Hutch only accepts live-listed models rather than fabricating ids.",
        ..integration(
            "volcengine",
            "Volcengine (Doubao)",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://ark.cn-beijing.volces.com/api/v3",
            PriceSource::RateSheet(&["volcengine", "bytedance"]),
        )
    },
    ProviderIntegration {
        aliases: &["tencent-tokenhub", "hunyuan", "tencent-cloud"],
        auth: TENCENT_ROUTES,
        capabilities: WIRE_OPENAI,
        not_wired: NOT_WIRED_MEDIA,
        endpoints: &[
            EndpointVariant::new(
                "tokenhub",
                "TokenHub",
                "https://tokenhub.tencentmaas.com/v1",
                Some("cn"),
                "Default TokenHub endpoint.",
            ),
            EndpointVariant::new(
                "tokenhub-intl",
                "TokenHub global",
                "https://tokenhub-intl.tencentmaas.com/v1",
                None,
                "Global TokenHub endpoint.",
            ),
            EndpointVariant::new(
                "tokenplan",
                "TokenPlan",
                "https://api.lkeap.cloud.tencent.com/plan/v3",
                Some("cn"),
                "TokenPlan endpoint with a separate key and allowance.",
            ),
        ],
        notes: "Tencent Hunyuan through TokenHub/TokenPlan; distinct keys and hosts stay separate account routes.",
        ..integration(
            "tencent",
            "Tencent Cloud",
            IntegrationGroup::FirstParty,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://tokenhub.tencentmaas.com/v1",
            PriceSource::RateSheet(&["tencent", "hunyuan"]),
        )
    },
];
