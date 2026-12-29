//! Provider/model catalog view builders. Keeps the public catalog module small
//! while preserving one read model over provider records and definitions.

use crate::json::Json;
use crate::time::unix_millis;

use super::auth::{self, AccountProfile, AuthKind};
use super::catalog::CatalogQuery;
use super::catalog_models::{
    model_brief, model_matches_capability, model_summary, model_view, provider_capability_names,
};
use super::definition::{ProviderDefinition, ProviderProtocol};
use super::runtime::RuntimeId;
use super::types::ProviderRecord;

mod entries;
use entries::{detail_entries, identity_entries};

pub(super) fn category_of(definition: &ProviderDefinition) -> &'static str {
    if definition.local {
        return "local";
    }
    if definition.plan
        || matches!(
            definition.group,
            super::matrix::IntegrationGroup::Subscription
        )
    {
        return "subscriptions";
    }
    "hosted"
}

fn provider_runtimes(
    record: Option<&ProviderRecord>,
    definition: &ProviderDefinition,
) -> Vec<RuntimeId> {
    if let Some(record) = record {
        let parsed: Vec<RuntimeId> = record
            .provider
            .runtimes
            .iter()
            .filter_map(|id| RuntimeId::parse(id))
            .collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }
    definition.runtimes.clone()
}

fn protocol_of(
    record: Option<&ProviderRecord>,
    definition: &ProviderDefinition,
) -> ProviderProtocol {
    record
        .and_then(|record| record.provider.protocol.as_deref())
        .and_then(ProviderProtocol::parse)
        .unwrap_or(definition.protocol)
}

fn account_fallback(record: Option<&ProviderRecord>) -> Option<AccountProfile> {
    let record = record?;
    let now = auth::now_seconds();
    Some(AccountProfile {
        id: "default".to_string(),
        provider_id: record.provider.id.clone(),
        label: record.provider.display_name.clone(),
        auth_kind: AuthKind::from_auth_method(record.provider.auth.method),
        credential_ref: record.provider.auth.credential_ref.clone(),
        account_identifier: None,
        scopes: Vec::new(),
        expires_at: None,
        created_at: now,
        updated_at: now,
        selected: true,
    })
}

fn accounts_json(
    stored: &auth::StoredAccounts,
    provider_id: &str,
    record: Option<&ProviderRecord>,
) -> Json {
    let mut profiles: Vec<AccountProfile> = stored
        .accounts_for(provider_id)
        .into_iter()
        .cloned()
        .collect();
    if profiles.is_empty()
        && let Some(fallback) = account_fallback(record)
    {
        profiles.push(fallback);
    }
    Json::Array(profiles.iter().map(auth::account_view).collect())
}

pub(super) fn provider_entry(
    definition: &ProviderDefinition,
    record: Option<&ProviderRecord>,
    stored_accounts: &auth::StoredAccounts,
    marker: &Json,
    detail: bool,
    query: &CatalogQuery,
) -> Option<Json> {
    if query
        .category
        .as_deref()
        .is_some_and(|category| category != category_of(definition))
    {
        return None;
    }
    if query.group.is_some_and(|group| group != definition.group) {
        return None;
    }
    let now_ms = i64::try_from(unix_millis()).unwrap_or(i64::MAX);
    let runtimes = provider_runtimes(record, definition);
    let protocol = protocol_of(record, definition);
    let (status, connected) = provider_status(definition, record, marker);
    let models = filtered_models(definition, record, &runtimes, detail, query, now_ms)?;
    let mut entries = base_entries(
        definition,
        record,
        stored_accounts,
        &runtimes,
        protocol,
        status,
        connected,
        &models,
    );
    if detail {
        detail_entries(&mut entries, definition, record, models);
    } else {
        entries.push((
            "models".to_string(),
            Json::Array(models.iter().map(model_brief).collect()),
        ));
    }
    Some(Json::Object(entries))
}

fn provider_status(
    definition: &ProviderDefinition,
    record: Option<&ProviderRecord>,
    marker: &Json,
) -> (&'static str, bool) {
    let connected = record.is_some()
        && crate::setup::state::marker_string(marker, "provider")
            .as_deref()
            .is_some_and(|id| id == definition.id);
    let status = if definition.prohibited_reason.is_some() {
        "prohibited"
    } else if connected {
        "connected"
    } else if record.is_some() {
        "configured"
    } else {
        "not_connected"
    };
    (status, connected)
}

fn filtered_models(
    definition: &ProviderDefinition,
    record: Option<&ProviderRecord>,
    runtimes: &[RuntimeId],
    detail: bool,
    query: &CatalogQuery,
    now_ms: i64,
) -> Option<Vec<Json>> {
    let Some(record) = record else {
        return if query.capability.is_some() {
            None
        } else {
            Some(Vec::new())
        };
    };
    let models: Vec<Json> = record
        .models
        .iter()
        .filter(|model| {
            query.capability.is_none_or(|capability| {
                model_matches_capability(definition, &record.provider, runtimes, model, capability)
            })
        })
        .map(|model| {
            if detail {
                model_view(definition, &record.provider, runtimes, model, now_ms)
            } else {
                model_summary(definition, &record.provider, runtimes, model, now_ms)
            }
        })
        .collect();
    if query.capability.is_some() && models.is_empty() {
        return None;
    }
    Some(models)
}

#[allow(clippy::too_many_arguments)]
fn base_entries(
    definition: &ProviderDefinition,
    record: Option<&ProviderRecord>,
    stored_accounts: &auth::StoredAccounts,
    runtimes: &[RuntimeId],
    protocol: ProviderProtocol,
    status: &str,
    connected: bool,
    models: &[Json],
) -> Vec<(String, Json)> {
    let mut entries = identity_entries(definition, protocol, status, connected, runtimes);
    append_catalog_entries(
        &mut entries,
        definition,
        record,
        stored_accounts,
        runtimes,
        models,
    );
    entries
}

fn append_catalog_entries(
    entries: &mut Vec<(String, Json)>,
    definition: &ProviderDefinition,
    record: Option<&ProviderRecord>,
    stored_accounts: &auth::StoredAccounts,
    runtimes: &[RuntimeId],
    models: &[Json],
) {
    let api_base = record
        .map(|record| Json::string(&record.provider.api_base))
        .unwrap_or_else(|| Json::from(definition.api_base.clone()));
    entries.push((
        "accounts".to_string(),
        accounts_json(stored_accounts, &definition.id, record),
    ));
    entries.push(("model_count".to_string(), Json::from(models.len())));
    entries.push((
        "capabilities".to_string(),
        Json::Array(
            provider_capability_names(definition, record, runtimes)
                .into_iter()
                .map(Json::string)
                .collect(),
        ),
    ));
    entries.push(("configured".to_string(), Json::from(record.is_some())));
    entries.push(("api_base".to_string(), api_base));
}
