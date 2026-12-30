//! Shared metadata model for the provider integration matrix.
//!
//! Every provider, coding runtime, local server and gateway is described once
//! here and joined into the existing catalog, setup, metadata and router code.
//! Authentication routes and provider-level capabilities are explicit: nothing
//! is advertised as supported until an adapter or verified flow exists.

use super::super::auth::AuthKind;
use super::super::capability_matrix::CapabilityName;
use super::super::protocol::ProviderProtocol;
use super::super::runtime::RuntimeId;
use super::super::types::ProviderKind;

pub use super::model_impl::integration;

/// Where prices and limits come from for a hosted provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceSource {
    /// The provider's own models API, handled by the OpenRouter fetcher.
    OpenRouter,
    /// The provider's own models API carries price and limits per model.
    ModelsApi,
    /// The rate sheet, under the first listed catalog id that prices the model.
    RateSheet(&'static [&'static str]),
    /// Local models are pinned at zero cost with no network price lookup.
    Pinned,
}

/// Highest-level catalog group. Distinct groups can share a family name (for
/// example OpenCode Zen and OpenCode Go) when billing or authentication differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegrationGroup {
    FirstParty,
    CodingRuntime,
    EnterpriseCloud,
    HostedInference,
    Gateway,
    ThirdPartyProxy,
    Local,
    Subscription,
}

/// Honest status of one integration in this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegrationStatus {
    Supported,
    Partial,
    Restricted,
    Unverified,
    Unsupported,
    Deprecated,
}

/// Status of one authentication route, independent of the model or runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthStatus {
    Supported,
    Partial,
    Unverified,
    Restricted,
    Prohibited,
    Unavailable,
}

/// Billing semantics attached to a provider or route. A subscription never
/// implies unlimited usage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillingMode {
    PayAsYouGo,
    Subscription,
    PlanAllowance,
    CloudMetered,
    Gateway,
    Free,
    Local,
    ThirdParty,
    Unknown,
}

/// One authentication option for a provider. Multiple routes are kept
/// separate even when they share a base URL because accounts, subscriptions
/// and billing differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthRoute {
    pub kind: AuthKind,
    pub label: &'static str,
    pub status: AuthStatus,
    pub billing: BillingMode,
    pub note: &'static str,
    pub alternative: Option<&'static str>,
}

/// Shape of the provider's live model listing endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelsShape {
    OpenAiData,
    GeminiNative,
    OllamaTags,
    LmStudio,
    Bedrock,
    None,
}

/// A regional or plan-specific endpoint for a provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndpointVariant {
    pub id: &'static str,
    pub label: &'static str,
    pub api_base: &'static str,
    pub region: Option<&'static str>,
    pub note: &'static str,
}

/// One registered provider or runtime entry. Everything here is static
/// metadata; secrets are always referenced through the credential store.
#[derive(Clone, Copy, Debug)]
pub struct ProviderIntegration {
    pub id: &'static str,
    pub display_name: &'static str,
    pub aliases: &'static [&'static str],
    pub group: IntegrationGroup,
    pub kind: ProviderKind,
    pub protocol: ProviderProtocol,
    /// Canonical first-party protocol this endpoint is compatible with.
    pub compatible_of: Option<&'static str>,
    pub api_base: Option<&'static str>,
    pub models_url: Option<&'static str>,
    pub models_shape: ModelsShape,
    pub prices: PriceSource,
    pub default_model: Option<&'static str>,
    pub session_header: Option<&'static str>,
    pub organization_header: Option<&'static str>,
    pub project_header: Option<&'static str>,
    pub api_version: Option<&'static str>,
    pub plan: bool,
    pub local: bool,
    pub billing: BillingMode,
    pub auth: &'static [AuthRoute],
    pub runtimes: &'static [RuntimeId],
    pub status: IntegrationStatus,
    /// Provider-level capabilities wired by a real adapter. Per-model
    /// capabilities still come from live metadata.
    pub capabilities: &'static [CapabilityName],
    /// Upstream services recognised in the discovery matrix but not wired to a
    /// native adapter here; exposed as unsupported/unverified, never as
    /// supported.
    pub not_wired: &'static [CapabilityName],
    pub endpoints: &'static [EndpointVariant],
    pub prohibition: Option<&'static str>,
    pub notes: &'static str,
}
