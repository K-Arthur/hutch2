//! Static description of one media or speech provider integration.
//!
//! Secrets are never stored here; each API-key route names the credential
//! reference pattern (`keychain:<service>/<provider id>`), and local servers
//! are limited to validated loopback or custom endpoints.

use crate::json::Json;
use crate::provider::matrix::{AuthRoute, IntegrationStatus};

use super::capabilities::{
    CapabilityState, MediaCapability, MediaCategory, matrix_json, names_json, state_of,
};

/// How an endpoint is validated before any request is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointPolicyKind {
    /// Built-in provider host over public HTTPS.
    Fixed,
    /// Operator-configured endpoint; loopback HTTP or public HTTPS.
    Custom,
}

impl EndpointPolicyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed_https",
            Self::Custom => "custom_endpoint",
        }
    }
}

/// Where the operator gets model ids. No catalog is invented in code: the
/// request carries an explicit model unless the provider is workflow-driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSource {
    /// Provider publishes a models endpoint; discovery is not yet wired here,
    /// so the operator supplies the exact model id from the provider console.
    ProviderCatalog,
    /// The operator supplies a model path or workflow; capabilities depend on it.
    OperatorSupplied,
    /// No model id (local workflow execution).
    Workflow,
}

impl ModelSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProviderCatalog => "provider_catalog",
            Self::OperatorSupplied => "operator_supplied",
            Self::Workflow => "workflow",
        }
    }
}

/// How the integration proves it is connected before generation is enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationMethod {
    /// A documented read-only provider endpoint validates the credential.
    ReadCheck,
    /// A local service probe validates the server and its installed nodes.
    Probe,
    /// The provider has no verified read-only check; a billable smoke test is
    /// required and is never run implicitly.
    BillableSmokeRequired,
}

impl VerificationMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadCheck => "read_check",
            Self::Probe => "probe",
            Self::BillableSmokeRequired => "billable_smoke_required",
        }
    }
}

/// One registered media provider. `capabilities` are wired by an adapter in
/// this build, `conditional` depend on a user-selected model or workflow, and
/// `unverified` are documented upstream but blocked until a live check passes.
#[derive(Clone, Copy, Debug)]
pub struct MediaProvider {
    pub id: &'static str,
    pub display_name: &'static str,
    pub aliases: &'static [&'static str],
    pub categories: &'static [MediaCategory],
    pub api_base: &'static str,
    pub docs_url: &'static str,
    pub auth: &'static [AuthRoute],
    pub endpoint_policy: EndpointPolicyKind,
    pub model_source: ModelSource,
    pub verification: VerificationMethod,
    pub status: IntegrationStatus,
    pub capabilities: &'static [MediaCapability],
    pub conditional: &'static [MediaCapability],
    pub unverified: &'static [MediaCapability],
    pub notes: &'static str,
}

impl MediaProvider {
    pub fn state(&self, capability: MediaCapability) -> CapabilityState {
        state_of(
            self.capabilities,
            self.conditional,
            self.unverified,
            capability,
        )
    }

    pub fn selectable(&self, capability: MediaCapability) -> bool {
        self.state(capability).is_selectable()
    }

    pub fn is_local(&self) -> bool {
        self.endpoint_policy != EndpointPolicyKind::Fixed
    }

    pub fn credential_ref(&self) -> String {
        format!(
            "keychain:{}/{}",
            crate::setup::catalog::keychain_service(),
            self.id
        )
    }

    /// Whether an API key route can be stored for this provider.
    pub fn requires_key(&self) -> bool {
        self.auth.iter().any(|route| {
            route.kind == crate::provider::auth::AuthKind::ApiKey && route.status.is_connectable()
        })
    }

    /// Summary row for the provider directory.
    pub fn summary_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(self.id)),
            ("name", Json::string(self.display_name)),
            (
                "aliases",
                Json::Array(
                    self.aliases
                        .iter()
                        .map(|alias| Json::string(*alias))
                        .collect(),
                ),
            ),
            (
                "categories",
                Json::Array(
                    self.categories
                        .iter()
                        .map(|category| Json::string(category.as_str()))
                        .collect(),
                ),
            ),
            ("local", Json::from(self.is_local())),
            ("api_base", Json::string(self.api_base)),
            ("docs_url", Json::string(self.docs_url)),
            ("status", Json::string(self.status.as_str())),
            ("requires_key", Json::from(self.requires_key())),
            ("credential_ref", Json::string(self.credential_ref())),
            (
                "endpoint_policy",
                Json::string(self.endpoint_policy.as_str()),
            ),
            ("model_source", Json::string(self.model_source.as_str())),
            ("verification", Json::string(self.verification.as_str())),
            (
                "auth_routes",
                Json::Array(self.auth.iter().map(AuthRoute::to_json).collect()),
            ),
            ("notes", Json::string(self.notes)),
            (
                "capabilities",
                matrix_json(self.capabilities, self.conditional, self.unverified),
            ),
            ("supported_capabilities", names_json(self.capabilities)),
            ("conditional_capabilities", names_json(self.conditional)),
            ("unverified_capabilities", names_json(self.unverified)),
        ])
    }

    /// Full provider detail: auth routes, capability matrix and notes.
    pub fn detail_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(self.id)),
            ("name", Json::string(self.display_name)),
            (
                "aliases",
                Json::Array(
                    self.aliases
                        .iter()
                        .map(|alias| Json::string(*alias))
                        .collect(),
                ),
            ),
            (
                "categories",
                Json::Array(
                    self.categories
                        .iter()
                        .map(|category| Json::string(category.as_str()))
                        .collect(),
                ),
            ),
            ("local", Json::from(self.is_local())),
            ("api_base", Json::string(self.api_base)),
            ("docs_url", Json::string(self.docs_url)),
            ("status", Json::string(self.status.as_str())),
            ("requires_key", Json::from(self.requires_key())),
            ("credential_ref", Json::string(self.credential_ref())),
            (
                "endpoint_policy",
                Json::string(self.endpoint_policy.as_str()),
            ),
            ("model_source", Json::string(self.model_source.as_str())),
            ("verification", Json::string(self.verification.as_str())),
            (
                "auth_routes",
                Json::Array(self.auth.iter().map(AuthRoute::to_json).collect()),
            ),
            (
                "capabilities",
                matrix_json(self.capabilities, self.conditional, self.unverified),
            ),
            ("supported_capabilities", names_json(self.capabilities)),
            ("conditional_capabilities", names_json(self.conditional)),
            ("unverified_capabilities", names_json(self.unverified)),
            ("notes", Json::string(self.notes)),
        ])
    }
}
