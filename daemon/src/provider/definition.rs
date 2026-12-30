//! Provider definitions: the API protocol, endpoints, auth options, regional
//! configuration and compatible execution runtimes for each provider Hutch
//! knows. Existing directory/local/subscription catalogs remain the source of
//! truth; this module joins them into one read model without adding a second
//! provider router.

use std::sync::OnceLock;

use super::auth::AuthKind;
use super::capability_matrix::CapabilityName;
use super::matrix::{
    self, AuthRoute, BillingMode, EndpointVariant, IntegrationGroup, IntegrationStatus,
    ModelsShape, ProviderIntegration,
};
use super::runtime::RuntimeId;

mod json;
use super::types::{ProviderInfo, ProviderKind};

pub use super::protocol::{ProtocolSupport, ProviderProtocol, protocol_support};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderDefinition {
    pub id: String,
    pub display_name: String,
    pub kind: ProviderKind,
    pub protocol: ProviderProtocol,
    pub api_base: Option<String>,
    pub models_url: Option<String>,
    pub pricing_source: Option<String>,
    pub auth_methods: Vec<AuthKind>,
    pub auth_routes: Vec<AuthRoute>,
    pub runtimes: Vec<RuntimeId>,
    pub local: bool,
    pub plan: bool,
    pub session_header: Option<String>,
    pub default_model: Option<String>,
    pub prohibited_reason: Option<String>,
    pub region: Option<String>,
    pub supports_responses_api: bool,
    pub group: IntegrationGroup,
    pub status: IntegrationStatus,
    pub aliases: Vec<String>,
    pub compatible_of: Option<String>,
    pub billing: BillingMode,
    pub models_shape: ModelsShape,
    pub declared_capabilities: Vec<CapabilityName>,
    pub not_wired: Vec<CapabilityName>,
    pub endpoints: Vec<EndpointVariant>,
    pub organization_header: Option<String>,
    pub project_header: Option<String>,
    pub api_version: Option<String>,
    pub notes: String,
}

impl ProviderDefinition {
    pub fn accepts_auth(&self, kind: AuthKind) -> bool {
        self.auth_methods.contains(&kind)
    }

    pub fn supports_runtime(&self, runtime: RuntimeId) -> bool {
        self.runtimes.contains(&runtime)
    }
}

fn pricing_source(prices: matrix::PriceSource) -> &'static str {
    match prices {
        matrix::PriceSource::OpenRouter => "openrouter_models_api",
        matrix::PriceSource::ModelsApi => "provider_models_api",
        matrix::PriceSource::RateSheet(_) => "provider_rate_sheet",
        matrix::PriceSource::Pinned => "pinned",
    }
}

fn definition_from_integration(entry: &ProviderIntegration) -> ProviderDefinition {
    let auth_methods = entry
        .auth
        .iter()
        .filter(|route| route.status.is_connectable())
        .map(|route| route.kind)
        .collect::<Vec<_>>();
    let mut auth_methods = auth_methods;
    auth_methods.dedup();
    ProviderDefinition {
        id: entry.id.to_string(),
        display_name: entry.display_name.to_string(),
        kind: entry.kind,
        protocol: entry.protocol,
        api_base: entry.api_base.map(str::to_string),
        models_url: entry.models_url.map(str::to_string),
        pricing_source: Some(pricing_source(entry.prices).to_string()),
        auth_methods,
        auth_routes: entry.auth.to_vec(),
        runtimes: entry.runtimes.to_vec(),
        local: entry.local,
        plan: entry.plan,
        session_header: entry.session_header.map(str::to_string),
        default_model: entry.default_model.map(str::to_string),
        prohibited_reason: entry.prohibition.map(str::to_string),
        region: entry
            .endpoints
            .iter()
            .find_map(|endpoint| endpoint.region)
            .map(str::to_string),
        supports_responses_api: entry.kind.supports_responses_api()
            || matches!(entry.protocol, ProviderProtocol::OpenAiResponses),
        group: entry.group,
        status: entry.status,
        aliases: entry
            .aliases
            .iter()
            .map(|alias| (*alias).to_string())
            .collect(),
        compatible_of: entry.compatible_of.map(str::to_string),
        billing: entry.billing,
        models_shape: entry.models_shape,
        declared_capabilities: entry.capabilities.to_vec(),
        not_wired: entry.not_wired.to_vec(),
        endpoints: entry.endpoints.to_vec(),
        organization_header: entry.organization_header.map(str::to_string),
        project_header: entry.project_header.map(str::to_string),
        api_version: entry.api_version.map(str::to_string),
        notes: entry.notes.to_string(),
    }
}

fn build_definitions() -> Vec<ProviderDefinition> {
    matrix::all()
        .iter()
        .map(definition_from_integration)
        .collect()
}

/// Every built-in provider definition, once per canonical id.
pub fn definitions() -> &'static [ProviderDefinition] {
    static DEFINITIONS: OnceLock<Vec<ProviderDefinition>> = OnceLock::new();
    DEFINITIONS.get_or_init(build_definitions)
}

/// Look up a provider definition by canonical id or documented alias.
pub fn find(id: &str) -> Option<&'static ProviderDefinition> {
    let canonical = matrix::resolve_alias(id)?;
    definitions()
        .iter()
        .find(|definition| definition.id == canonical)
}

/// Definition for a stored provider record. Unknown custom records synthesize
/// a conservative definition from what the record declares.
pub fn for_provider(provider: &ProviderInfo) -> ProviderDefinition {
    if let Some(definition) = find(&provider.id) {
        return definition.clone();
    }
    let protocol = provider
        .protocol
        .as_deref()
        .and_then(ProviderProtocol::parse)
        .unwrap_or_else(|| provider.kind.default_protocol());
    let auth = super::auth::AuthKind::from_auth_method(provider.auth.method);
    ProviderDefinition {
        id: provider.id.clone(),
        display_name: provider.display_name.clone(),
        kind: provider.kind,
        protocol,
        api_base: Some(provider.api_base.clone()),
        models_url: None,
        pricing_source: None,
        auth_methods: vec![auth],
        auth_routes: Vec::new(),
        runtimes: vec![RuntimeId::DirectApi],
        local: provider.kind.is_local(),
        plan: false,
        session_header: None,
        default_model: None,
        prohibited_reason: None,
        region: provider.region.clone(),
        supports_responses_api: provider.kind.supports_responses_api()
            || matches!(protocol, ProviderProtocol::OpenAiResponses),
        group: if provider.kind.is_local() {
            IntegrationGroup::Local
        } else {
            IntegrationGroup::FirstParty
        },
        status: IntegrationStatus::Supported,
        aliases: Vec::new(),
        compatible_of: None,
        billing: BillingMode::Unknown,
        models_shape: ModelsShape::OpenAiData,
        declared_capabilities: Vec::new(),
        not_wired: Vec::new(),
        endpoints: Vec::new(),
        organization_header: None,
        project_header: None,
        api_version: None,
        notes: String::new(),
    }
}

pub fn matrix_entry(provider: &ProviderInfo) -> Option<&'static ProviderIntegration> {
    matrix::find(&provider.id)
}

#[cfg(test)]
#[path = "definition_tests.rs"]
mod tests;
