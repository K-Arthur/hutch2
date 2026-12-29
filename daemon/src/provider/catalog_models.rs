//! Model catalog view builders: identity, freshness, route capabilities and
//! summary/detail shapes.

use crate::json::Json;

use super::catalog::{CatalogFreshness, LIVE_METADATA_TTL_MS, freshness_for};
use super::definition::ProviderDefinition;
use super::model::{self, CapabilityName};
use super::runtime::RuntimeDefinition;
use super::runtime::{self, RuntimeId};
use super::types::{ProviderInfo, ProviderRecord};

pub(super) fn model_freshness(
    model: &super::types::ModelMetadata,
    now_ms: i64,
) -> CatalogFreshness {
    freshness_for(
        &model.metadata_source,
        model.fetched_at.as_deref(),
        now_ms,
        LIVE_METADATA_TTL_MS,
    )
}

pub(super) fn route_view(
    definition: &ProviderDefinition,
    runtime: &RuntimeDefinition,
    provider: &ProviderInfo,
    model: &super::types::ModelMetadata,
) -> Json {
    let capabilities = model::route_capability_matrix(definition, runtime, provider, model);
    let advertised: Vec<Json> = capabilities
        .advertised()
        .into_iter()
        .map(|name| Json::string(name.as_str()))
        .collect();
    Json::object(vec![
        ("runtime", Json::string(runtime.id.as_str())),
        ("available", Json::from(runtime.available)),
        ("capabilities", capabilities.to_json()),
        ("advertised", Json::Array(advertised)),
    ])
}

pub(super) fn model_view(
    definition: &ProviderDefinition,
    provider: &ProviderInfo,
    record_runtimes: &[RuntimeId],
    model: &super::types::ModelMetadata,
    now_ms: i64,
) -> Json {
    let identity = model::identity_for(&provider.id, provider.kind, model);
    let freshness = model_freshness(model, now_ms);
    let mut entries = match super::encode::model_json(model) {
        Json::Object(entries) => entries,
        _ => Vec::new(),
    };
    entries.push(("identity".to_string(), identity.to_json()));
    entries.push((
        "metadata_freshness".to_string(),
        Json::string(freshness.as_str()),
    ));
    entries.push((
        "live_verified".to_string(),
        Json::from(freshness.is_live_verified()),
    ));
    let routes: Vec<Json> = record_runtimes
        .iter()
        .map(|id| {
            let runtime = runtime::find(*id);
            route_view(definition, &runtime, provider, model)
        })
        .collect();
    entries.push(("routes".to_string(), Json::Array(routes)));
    Json::Object(entries)
}

pub(super) fn model_matches_capability(
    definition: &ProviderDefinition,
    provider: &ProviderInfo,
    runtimes: &[RuntimeId],
    model: &super::types::ModelMetadata,
    capability: CapabilityName,
) -> bool {
    runtimes.iter().any(|id| {
        let runtime = runtime::find(*id);
        model::route_capability_matrix(definition, &runtime, provider, model).supports(capability)
    })
}

pub(super) fn provider_capability_names(
    definition: &ProviderDefinition,
    record: Option<&ProviderRecord>,
    runtimes: &[RuntimeId],
) -> Vec<String> {
    let Some(record) = record else {
        return Vec::new();
    };
    let mut names = std::collections::BTreeSet::new();
    for model in &record.models {
        for name in model_capability_union(definition, &record.provider, runtimes, model) {
            names.insert(name);
        }
    }
    names.into_iter().collect()
}

pub(super) fn model_capability_union(
    definition: &ProviderDefinition,
    provider: &ProviderInfo,
    runtimes: &[RuntimeId],
    model: &super::types::ModelMetadata,
) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    for id in runtimes {
        let runtime = runtime::find(*id);
        let matrix = model::route_capability_matrix(definition, &runtime, provider, model);
        for name in matrix.advertised() {
            names.insert(name.as_str().to_string());
        }
    }
    names.into_iter().collect()
}

pub(super) fn model_summary(
    definition: &ProviderDefinition,
    provider: &ProviderInfo,
    runtimes: &[RuntimeId],
    model: &super::types::ModelMetadata,
    now_ms: i64,
) -> Json {
    let identity = model::identity_for(&provider.id, provider.kind, model);
    Json::object(vec![
        ("id", Json::string(&model.id)),
        ("display_name", Json::string(&model.display_name)),
        ("canonical_id", Json::string(&identity.canonical_id)),
        (
            "metadata_freshness",
            Json::string(model_freshness(model, now_ms).as_str()),
        ),
        ("context_length", Json::from(model.context_length)),
        ("max_output_tokens", Json::from(model.max_output_tokens)),
        (
            "capabilities",
            Json::Array(
                model_capability_union(definition, provider, runtimes, model)
                    .into_iter()
                    .map(Json::string)
                    .collect(),
            ),
        ),
    ])
}

pub(super) fn model_brief(model: &Json) -> Json {
    Json::object(vec![
        ("id", model.get("id").cloned().unwrap_or(Json::Null)),
        (
            "display_name",
            model.get("display_name").cloned().unwrap_or(Json::Null),
        ),
    ])
}
