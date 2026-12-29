//! Provider catalog, model catalog freshness and capability-filtered read
//! models. This is a read model over existing provider records, account
//! profiles, definitions and runtime definitions; it never returns secrets.

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::Json;
use crate::time::parse_millis;

use super::auth;
use super::catalog_view::provider_entry;
use super::definition;
use super::model::{self, CapabilityMatrix, CapabilityName, CapabilityState, ModelIdentity};
use super::runtime::{self, RuntimeId};
use super::store_config;
use super::types::{ProviderInfo, ProviderRecord};

pub const LIVE_METADATA_TTL_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogFreshness {
    Live,
    Stale,
    Pinned,
    Unverified,
}

impl CatalogFreshness {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Stale => "stale",
            Self::Pinned => "pinned",
            Self::Unverified => "unverified",
        }
    }

    pub fn is_live_verified(self) -> bool {
        self == Self::Live
    }
}

/// Compute freshness without ever presenting old or pinned metadata as live.
pub fn freshness_for(
    metadata_source: &str,
    fetched_at: Option<&str>,
    now_ms: i64,
    ttl_ms: i64,
) -> CatalogFreshness {
    match metadata_source {
        "pinned" => CatalogFreshness::Pinned,
        "live" => match fetched_at.and_then(parse_millis) {
            Some(fetched) if now_ms.saturating_sub(fetched) <= ttl_ms => CatalogFreshness::Live,
            Some(_) => CatalogFreshness::Stale,
            None => CatalogFreshness::Unverified,
        },
        _ => CatalogFreshness::Unverified,
    }
}

pub struct CatalogQuery {
    pub category: Option<String>,
    pub capability: Option<CapabilityName>,
    pub group: Option<super::matrix::IntegrationGroup>,
}

impl CatalogQuery {
    pub fn parse(category: Option<&str>, capability: Option<&str>) -> Result<Self, String> {
        Self::parse_filtered(category, capability, None)
    }

    pub fn parse_filtered(
        category: Option<&str>,
        capability: Option<&str>,
        group: Option<&str>,
    ) -> Result<Self, String> {
        let capability = match capability.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => Some(
                CapabilityName::parse(value)
                    .ok_or_else(|| format!("unknown capability {value}"))?,
            ),
            None => None,
        };
        let category = match category.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) if matches!(value, "hosted" | "local" | "subscriptions") => {
                Some(value.to_string())
            }
            Some(value) => return Err(format!("unknown provider category {value}")),
            None => None,
        };
        let group = match group.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => Some(
                super::matrix::IntegrationGroup::parse(value)
                    .ok_or_else(|| format!("unknown provider group {value}"))?,
            ),
            None => None,
        };
        Ok(Self {
            category,
            capability,
            group,
        })
    }
}

fn load_provider_map(app_data: &Path) -> Result<BTreeMap<String, ProviderRecord>, String> {
    store_config::load_providers(app_data)
}

/// The provider directory read model. Filters by category and/or capability;
/// contains no secret values.
pub fn list(app_data: &Path, query: &CatalogQuery) -> Result<Json, String> {
    let records = load_provider_map(app_data)?;
    let providers: Vec<ProviderInfo> = records
        .values()
        .map(|record| record.provider.clone())
        .collect();
    let stored_accounts = auth::load_or_migrate(app_data, &providers)?;
    let marker = crate::setup::state::load_marker(app_data);
    let mut entries = Vec::new();
    for definition in definition::definitions() {
        let record = records.get(&definition.id);
        if let Some(entry) =
            provider_entry(definition, record, &stored_accounts, &marker, false, query)
        {
            entries.push(entry);
        }
    }
    let connected = marker
        .get("provider")
        .and_then(Json::as_str)
        .filter(|id| records.contains_key(*id))
        .is_some()
        && marker
            .get("test_run_id")
            .is_some_and(|value| !matches!(value, Json::Null));
    let all = definition::definitions();
    let local = all
        .iter()
        .filter(|definition| super::catalog_view::category_of(definition) == "local")
        .count();
    let subscriptions = all
        .iter()
        .filter(|definition| super::catalog_view::category_of(definition) == "subscriptions")
        .count();
    let hosted = all
        .iter()
        .filter(|definition| super::catalog_view::category_of(definition) == "hosted")
        .count();
    Ok(Json::object(vec![
        ("providers", Json::Array(entries)),
        (
            "counts",
            Json::object(vec![
                ("hosted", Json::from(hosted)),
                ("local", Json::from(local)),
                ("subscriptions", Json::from(subscriptions)),
                ("connected", Json::from(connected)),
            ]),
        ),
    ]))
}

/// One provider detail with models, identity, freshness, account metadata and
/// route-level capabilities.
pub fn detail(app_data: &Path, provider_id: &str) -> Result<Json, String> {
    let records = load_provider_map(app_data)?;
    let record = records.get(provider_id);
    let definition = match definition::find(provider_id) {
        Some(definition) => definition.clone(),
        None => match record {
            Some(record) => definition::for_provider(&record.provider),
            None => return Err(format!("unknown provider {provider_id}")),
        },
    };
    let providers: Vec<ProviderInfo> = records
        .values()
        .map(|record| record.provider.clone())
        .collect();
    let stored_accounts = auth::load_or_migrate(app_data, &providers)?;
    let marker = crate::setup::state::load_marker(app_data);
    let query = CatalogQuery {
        category: None,
        capability: None,
        group: None,
    };
    provider_entry(&definition, record, &stored_accounts, &marker, true, &query)
        .ok_or_else(|| format!("unknown provider {provider_id}"))
}

/// Models for one provider, used by the models route and detail view.
pub fn models(app_data: &Path, provider_id: &str) -> Result<Json, String> {
    let detail = detail(app_data, provider_id)?;
    let models = detail
        .get("models")
        .cloned()
        .unwrap_or_else(|| Json::Array(Vec::new()));
    Ok(Json::object(vec![
        ("provider", Json::string(provider_id)),
        ("models", models),
    ]))
}

/// Route-level capability report for one provider/model/runtime selection.
pub fn capability_matrix_for(
    provider: &ProviderInfo,
    model: &super::types::ModelMetadata,
    runtime_id: RuntimeId,
) -> Result<CapabilityMatrix, String> {
    let definition = definition::for_provider(provider);
    let runtime = runtime::find(runtime_id);
    if !definition.supports_runtime(runtime_id) {
        return Err(format!(
            "provider {} does not support runtime {}",
            provider.id,
            runtime_id.as_str()
        ));
    }
    Ok(model::route_capability_matrix(
        &definition,
        &runtime,
        provider,
        model,
    ))
}

/// Whether a model advertises a capability on any supported route.
pub fn advertises(
    provider: &ProviderInfo,
    model: &super::types::ModelMetadata,
    capability: CapabilityName,
) -> bool {
    let definition = definition::for_provider(provider);
    let runtimes: Vec<RuntimeId> = definition.runtimes.clone();
    runtimes.iter().map(|id| runtime::find(*id)).any(|runtime| {
        model::route_capability_matrix(&definition, &runtime, provider, model).state(capability)
            == CapabilityState::Supported
    })
}

/// Identity helper exported for read-model tests and other modules.
pub fn identity_of(provider: &ProviderInfo, model: &super::types::ModelMetadata) -> ModelIdentity {
    model::identity_for(&provider.id, provider.kind, model)
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;
