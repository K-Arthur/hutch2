//! Method implementations and const constructor for matrix metadata types.

use super::model::*;
use crate::provider::auth::AuthKind;
use crate::provider::protocol::ProviderProtocol;
use crate::provider::runtime::RuntimeId;
use crate::provider::types::ProviderKind;

impl IntegrationGroup {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FirstParty => "first_party",
            Self::CodingRuntime => "coding_runtime",
            Self::EnterpriseCloud => "enterprise_cloud",
            Self::HostedInference => "hosted_inference",
            Self::Gateway => "gateway",
            Self::ThirdPartyProxy => "third_party_proxy",
            Self::Local => "local",
            Self::Subscription => "subscription",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "first_party" => Self::FirstParty,
            "coding_runtime" => Self::CodingRuntime,
            "enterprise_cloud" => Self::EnterpriseCloud,
            "hosted_inference" => Self::HostedInference,
            "gateway" => Self::Gateway,
            "third_party_proxy" => Self::ThirdPartyProxy,
            "local" => Self::Local,
            "subscription" => Self::Subscription,
            _ => return None,
        })
    }

    /// Existing C1 catalog category used by clients and filters.
    pub fn category(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Subscription => "subscriptions",
            _ => "hosted",
        }
    }
}

impl IntegrationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Partial => "partial",
            Self::Restricted => "restricted",
            Self::Unverified => "unverified",
            Self::Unsupported => "unsupported",
            Self::Deprecated => "deprecated",
        }
    }

    pub fn is_usable(self) -> bool {
        matches!(self, Self::Supported | Self::Partial)
    }
}

impl AuthStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Partial => "partial",
            Self::Unverified => "unverified",
            Self::Restricted => "restricted",
            Self::Prohibited => "prohibited",
            Self::Unavailable => "unavailable",
        }
    }

    pub fn is_connectable(self) -> bool {
        matches!(self, Self::Supported | Self::Partial)
    }
}

impl BillingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PayAsYouGo => "pay_as_you_go",
            Self::Subscription => "subscription",
            Self::PlanAllowance => "plan_allowance",
            Self::CloudMetered => "cloud_metered",
            Self::Gateway => "gateway",
            Self::Free => "free",
            Self::Local => "local",
            Self::ThirdParty => "third_party",
            Self::Unknown => "unknown",
        }
    }
}

impl AuthRoute {
    pub const fn new(
        kind: AuthKind,
        label: &'static str,
        status: AuthStatus,
        billing: BillingMode,
        note: &'static str,
    ) -> Self {
        Self {
            kind,
            label,
            status,
            billing,
            note,
            alternative: None,
        }
    }

    pub const fn with_alternative(mut self, alternative: &'static str) -> Self {
        self.alternative = Some(alternative);
        self
    }
}

impl ModelsShape {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiData => "openai_data",
            Self::GeminiNative => "gemini_native",
            Self::OllamaTags => "ollama_tags",
            Self::LmStudio => "lmstudio",
            Self::Bedrock => "bedrock",
            Self::None => "none",
        }
    }
}

impl EndpointVariant {
    pub const fn new(
        id: &'static str,
        label: &'static str,
        api_base: &'static str,
        region: Option<&'static str>,
        note: &'static str,
    ) -> Self {
        Self {
            id,
            label,
            api_base,
            region,
            note,
        }
    }
}

impl ProviderIntegration {
    /// Whether this entry can be connected through the API-key/plan-key setup
    /// route. Restricted or runtime-only entries deliberately return false.
    pub fn connectable_with_key(&self) -> bool {
        self.api_base.is_some()
            && self.status.is_usable()
            && self
                .auth
                .iter()
                .any(|route| route.kind.resolves_api_secret() && route.status.is_connectable())
    }

    /// API-key connectability specifically (used to reject plan-only routes in
    /// the ordinary provider-key route).
    pub fn connectable_with_api_key(&self) -> bool {
        self.api_base.is_some()
            && self.status.is_usable()
            && self.auth.iter().any(|route| {
                matches!(route.kind, AuthKind::ApiKey | AuthKind::Environment)
                    && route.status.is_connectable()
            })
    }

    pub fn supports_runtime(&self, runtime: RuntimeId) -> bool {
        self.runtimes.contains(&runtime)
    }

    pub fn accepts_auth(&self, kind: AuthKind) -> bool {
        self.auth
            .iter()
            .any(|route| route.kind == kind && route.status.is_connectable())
    }
}

pub const fn integration(
    id: &'static str,
    display_name: &'static str,
    group: IntegrationGroup,
    kind: ProviderKind,
    protocol: ProviderProtocol,
    api_base: &'static str,
    prices: PriceSource,
) -> ProviderIntegration {
    ProviderIntegration {
        id,
        display_name,
        aliases: &[],
        group,
        kind,
        protocol,
        compatible_of: None,
        api_base: Some(api_base),
        models_url: None,
        models_shape: ModelsShape::OpenAiData,
        prices,
        default_model: None,
        session_header: None,
        organization_header: None,
        project_header: None,
        api_version: None,
        plan: false,
        local: false,
        billing: BillingMode::PayAsYouGo,
        auth: &[],
        runtimes: &[RuntimeId::DirectApi],
        status: IntegrationStatus::Supported,
        capabilities: &[],
        not_wired: &[],
        endpoints: &[],
        prohibition: None,
        notes: "",
    }
}
