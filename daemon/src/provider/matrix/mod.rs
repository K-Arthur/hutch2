//! The provider integration matrix: one registered definition per canonical id
//! across first-party providers, coding runtimes, enterprise clouds, gateways,
//! local servers and subscriptions.
//!
//! Entries are split across small modules by category. Nothing here contains
//! secrets; credential values stay behind the credential-store allowlist.

pub mod common;
pub mod enterprise;
pub mod first_party;
pub mod gateways;
pub mod gateways_extra;
pub mod local;
pub mod model;
mod model_impl;
mod model_json;
pub mod subscriptions;

use std::sync::LazyLock;

pub use model::{
    AuthRoute, AuthStatus, BillingMode, EndpointVariant, IntegrationGroup, IntegrationStatus,
    ModelsShape, PriceSource, ProviderIntegration,
};

use super::auth::AuthKind;

fn build() -> Vec<ProviderIntegration> {
    let mut entries = Vec::new();
    entries.extend_from_slice(first_party::western::ENTRIES);
    entries.extend_from_slice(first_party::western_extra::ENTRIES);
    entries.extend_from_slice(first_party::coding::ENTRIES);
    entries.extend_from_slice(first_party::chinese::ENTRIES);
    entries.extend_from_slice(first_party::chinese_zai::ENTRIES);
    entries.extend_from_slice(first_party::chinese_plan::ENTRIES);
    entries.extend_from_slice(enterprise::ENTRIES);
    entries.extend_from_slice(gateways::ENTRIES);
    entries.extend_from_slice(gateways_extra::ENTRIES);
    entries.extend_from_slice(local::ENTRIES);
    entries.extend_from_slice(subscriptions::ENTRIES);
    entries
}

/// Every registered integration, once per canonical id.
pub static ALL: LazyLock<Vec<ProviderIntegration>> = LazyLock::new(build);

/// All registered provider/runtime integrations.
pub fn all() -> &'static [ProviderIntegration] {
    &ALL
}

/// Exact canonical id lookup. Use `resolve_alias` first for user input.
pub fn get(id: &str) -> Option<&'static ProviderIntegration> {
    ALL.iter().find(|entry| entry.id == id)
}

/// Resolve a canonical id or one of its documented aliases.
pub fn resolve_alias(id: &str) -> Option<&'static str> {
    let needle = id.trim();
    if needle.is_empty() {
        return None;
    }
    ALL.iter()
        .find(|entry| {
            entry.id.eq_ignore_ascii_case(needle)
                || entry
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(needle))
        })
        .map(|entry| entry.id)
}

/// Canonical lookup accepting aliases (case-insensitive for ASCII ids).
pub fn find(id: &str) -> Option<&'static ProviderIntegration> {
    resolve_alias(id).and_then(get)
}

/// Entries in one group, in registration order.
pub fn by_group(group: IntegrationGroup) -> Vec<&'static ProviderIntegration> {
    ALL.iter().filter(|entry| entry.group == group).collect()
}

/// Whether a provider advertises a capability on at least one wired runtime.
pub fn advertises_capability(
    entry: &ProviderIntegration,
    name: super::capability_matrix::CapabilityName,
) -> bool {
    entry.capabilities.contains(&name)
}

/// IDs that are intentionally not registered because the discovery matrix
/// could not verify an official identity/protocol. They stay documented in
/// `docs/provider-integration-matrix.md` instead of becoming fabricated rows.
pub const RESEARCH_ONLY: &[(&str, &str)] = &[(
    "inferrs",
    "No official provider documentation, endpoint or protocol could be verified; retained as ambiguous research only.",
)];

/// Whether an authentication route can actually connect with an API or plan key.
pub fn connectable_auth(entry: &ProviderIntegration) -> bool {
    entry.auth.iter().any(|route| {
        route.kind != AuthKind::None
            && route.kind.resolves_api_secret()
            && route.status.is_connectable()
    })
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[path = "tests_providers.rs"]
mod tests_providers;
