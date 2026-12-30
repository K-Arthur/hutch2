//! Enterprise cloud and deployment-scoped inference integrations.

use crate::provider::auth::AuthKind;
use crate::provider::capability_matrix::CapabilityName;
use crate::provider::matrix::common::*;
use crate::provider::matrix::model::{
    AuthRoute, AuthStatus, BillingMode, EndpointVariant, IntegrationGroup, IntegrationStatus,
    ModelsShape, PriceSource, ProviderIntegration, integration,
};
use crate::provider::protocol::ProviderProtocol;
use crate::provider::runtime::RuntimeId;
use crate::provider::types::ProviderKind;

const BEDROCK_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::CloudIdentity,
    "AWS SigV4 / IAM credential chain",
    AuthStatus::Unavailable,
    BillingMode::CloudMetered,
    "Hutch has no SigV4 signing adapter or AWS credential-chain resolver wired in this build; no API key is accepted in its place.",
)
.with_alternative("Bedrock Mantle bearer token or an OpenAI-compatible gateway")];

const BEDROCK_MANTLE_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "AWS Bedrock bearer token",
        AuthStatus::Supported,
        BillingMode::CloudMetered,
        "Explicit AWS_BEARER_TOKEN_BEDROCK bearer token; model billing stays on the AWS account.",
    ),
    AuthRoute::new(
        AuthKind::CloudIdentity,
        "IAM credential-chain bearer generation",
        AuthStatus::Unverified,
        BillingMode::CloudMetered,
        "AWS SDK-compatible IAM chain is documented upstream but not resolved by Hutch; use an explicit bearer token.",
    )
    .with_alternative("AWS Bedrock bearer token"),
];

const VERTEX_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::CloudIdentity,
    "Google Cloud ADC",
    AuthStatus::Unavailable,
    BillingMode::CloudMetered,
    "Project and region are deployment-specific and Hutch has no Google ADC token-exchange adapter wired in this build.",
)
.with_alternative("Anthropic API key (Claude) or Gemini API key")];

const FOUNDRY_ROUTES: &[AuthRoute] = &[
    AuthRoute::new(
        AuthKind::ApiKey,
        "Azure OpenAI / Foundry key",
        AuthStatus::Unverified,
        BillingMode::CloudMetered,
        "Key auth is supported upstream, but the Foundry resource endpoint is deployment-specific; Hutch does not yet accept the login resource path.",
    )
    .with_alternative("Configure a custom OpenAI-compatible endpoint with the Foundry deployment URL"),
    AuthRoute::new(
        AuthKind::CloudIdentity,
        "Microsoft Entra ID (Azure CLI)",
        AuthStatus::Unavailable,
        BillingMode::CloudMetered,
        "Entra token acquisition through `az account get-access-token` is not wired; tokens are never cached in Hutch metadata.",
    )
    .with_alternative("Azure OpenAI / Foundry key"),
];

pub const ENTRIES: &[ProviderIntegration] = &[
    ProviderIntegration {
        aliases: &["bedrock"],
        models_shape: ModelsShape::Bedrock,
        auth: BEDROCK_ROUTES,
        runtimes: &[RuntimeId::DirectApi, RuntimeId::EnterpriseInference],
        capabilities: &[],
        status: IntegrationStatus::Unsupported,
        endpoints: &[
            EndpointVariant::new(
                "us-east-1",
                "US East (N. Virginia)",
                "https://bedrock-runtime.us-east-1.amazonaws.com",
                Some("us-east-1"),
                "Regional Bedrock runtime host.",
            ),
            EndpointVariant::new(
                "us-west-2",
                "US West (Oregon)",
                "https://bedrock-runtime.us-west-2.amazonaws.com",
                Some("us-west-2"),
                "Regional Bedrock runtime host.",
            ),
            EndpointVariant::new(
                "eu-west-1",
                "Europe (Ireland)",
                "https://bedrock-runtime.eu-west-1.amazonaws.com",
                Some("eu-west-1"),
                "Regional Bedrock runtime host.",
            ),
        ],
        notes: "Amazon Bedrock Converse API requires per-model ids and AWS SigV4/credential-chain auth; not claimed supported until a signing adapter is wired.",
        ..integration(
            "amazon-bedrock",
            "Amazon Bedrock",
            IntegrationGroup::EnterpriseCloud,
            ProviderKind::Other,
            ProviderProtocol::BedrockConverse,
            "https://bedrock-runtime.us-east-1.amazonaws.com",
            PriceSource::RateSheet(&["amazon-bedrock"]),
        )
    },
    ProviderIntegration {
        aliases: &["bedrock-mantle"],
        auth: BEDROCK_MANTLE_ROUTES,
        runtimes: &[RuntimeId::DirectApi, RuntimeId::EnterpriseInference],
        capabilities: WIRE_OPENAI,
        status: IntegrationStatus::Partial,
        endpoints: &[
            EndpointVariant::new(
                "us-east-1",
                "US East (N. Virginia)",
                "https://bedrock-mantle.us-east-1.api.aws/v1",
                Some("us-east-1"),
                "Mantle OpenAI-compatible endpoint.",
            ),
            EndpointVariant::new(
                "us-west-2",
                "US West (Oregon)",
                "https://bedrock-mantle.us-west-2.api.aws/v1",
                Some("us-west-2"),
                "Mantle OpenAI-compatible endpoint.",
            ),
            EndpointVariant::new(
                "eu-central-1",
                "Europe (Frankfurt)",
                "https://bedrock-mantle.eu-central-1.api.aws/v1",
                Some("eu-central-1"),
                "Mantle OpenAI-compatible endpoint.",
            ),
        ],
        notes: "Bedrock Mantle OpenAI-compatible wire with an explicit bearer token; Claude models on Mantle need the Anthropic Messages wire, which is not mapped for this row yet.",
        ..integration(
            "amazon-bedrock-mantle",
            "Bedrock Mantle",
            IntegrationGroup::EnterpriseCloud,
            ProviderKind::Other,
            ProviderProtocol::OpenAiCompatible,
            "https://bedrock-mantle.us-east-1.api.aws/v1",
            PriceSource::ModelsApi,
        )
    },
    ProviderIntegration {
        aliases: &["anthropic-vertex-ai", "claude-vertex"],
        api_base: None,
        auth: VERTEX_ROUTES,
        runtimes: &[
            RuntimeId::DirectApi,
            RuntimeId::EnterpriseInference,
            RuntimeId::ManagedCloud,
        ],
        capabilities: &[],
        status: IntegrationStatus::Restricted,
        notes: "Anthropic on Vertex needs GCP ADC plus project/location-specific rawPredict URLs; separate from the official Anthropic API route.",
        ..integration(
            "anthropic-vertex",
            "Anthropic Vertex",
            IntegrationGroup::EnterpriseCloud,
            ProviderKind::Anthropic,
            ProviderProtocol::VertexAnthropic,
            "",
            PriceSource::RateSheet(&["anthropic"]),
        )
    },
    ProviderIntegration {
        aliases: &["vertex-ai"],
        api_base: None,
        auth: VERTEX_ROUTES,
        runtimes: &[
            RuntimeId::DirectApi,
            RuntimeId::EnterpriseInference,
            RuntimeId::ManagedCloud,
        ],
        capabilities: &[],
        status: IntegrationStatus::Restricted,
        notes: "Google Vertex AI needs ADC and project/location endpoints; use the Gemini API key route for direct API billing.",
        ..integration(
            "google-vertex",
            "Google Vertex AI",
            IntegrationGroup::EnterpriseCloud,
            ProviderKind::Other,
            ProviderProtocol::GeminiNative,
            "",
            PriceSource::RateSheet(&["google"]),
        )
    },
    ProviderIntegration {
        aliases: &["azure-ai-foundry", "foundry"],
        api_base: None,
        models_shape: ModelsShape::None,
        auth: FOUNDRY_ROUTES,
        runtimes: &[
            RuntimeId::DirectApi,
            RuntimeId::EnterpriseInference,
            RuntimeId::ManagedCloud,
        ],
        capabilities: &[],
        not_wired: &[
            CapabilityName::ImageGeneration,
            CapabilityName::SpeechSynthesis,
            CapabilityName::Transcription,
        ],
        status: IntegrationStatus::Restricted,
        notes: "Foundry deployments have resource- and deployment-specific OpenAI/Anthropic paths; MAI image generation and Entra token acquisition are not wired.",
        ..integration(
            "microsoft-foundry",
            "Microsoft Foundry",
            IntegrationGroup::EnterpriseCloud,
            ProviderKind::Other,
            ProviderProtocol::OpenAiChatCompletions,
            "",
            PriceSource::ModelsApi,
        )
    },
];
