//! Read-model views for the media-provider directory and detail routes.
//!
//! Every status shown here comes from stored account profiles, credential
//! presence checks and recorded live verification results. Unverified
//! providers are never reported as connected.

use std::path::Path;

use crate::json::Json;
use crate::provider::auth::{self, AccountProfile, StoredAccounts};
use crate::provider::credentials::CredentialStore;

use super::capabilities::{MediaCapability, MediaCategory};
use super::catalog;
use super::model::MediaProvider;
use super::selection;

#[derive(Clone, Debug, Default)]
pub struct MediaQuery {
    pub category: Option<MediaCategory>,
    pub capability: Option<MediaCapability>,
    pub search: Option<String>,
}

impl MediaQuery {
    pub fn parse(
        category: Option<&str>,
        capability: Option<&str>,
        search: Option<&str>,
    ) -> Result<Self, String> {
        let category = match category.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => Some(
                MediaCategory::parse(value)
                    .ok_or_else(|| format!("unknown media category {value}"))?,
            ),
            None => None,
        };
        let capability = match capability.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => Some(
                MediaCapability::parse(value)
                    .ok_or_else(|| format!("unknown media capability {value}"))?,
            ),
            None => None,
        };
        let search = search
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_ascii_lowercase());
        Ok(Self {
            category,
            capability,
            search,
        })
    }

    fn matches(&self, provider: &MediaProvider) -> bool {
        if let Some(category) = self.category
            && !provider.categories.contains(&category)
        {
            return false;
        }
        if let Some(capability) = self.capability
            && !provider.selectable(capability)
        {
            return false;
        }
        if let Some(search) = &self.search {
            let haystack = format!(
                "{} {} {} {}",
                provider.id,
                provider.display_name,
                provider.aliases.join(" "),
                provider.notes
            )
            .to_ascii_lowercase();
            if !haystack.contains(search) {
                return false;
            }
        }
        true
    }
}

fn load_accounts(app_data: &Path) -> Result<StoredAccounts, String> {
    let providers: Vec<_> = crate::provider::load_providers(app_data)?
        .values()
        .map(|record| record.provider.clone())
        .collect();
    auth::load_or_migrate(app_data, &providers)
}

fn account_json(
    app_data: &Path,
    profile: &AccountProfile,
    credentials: &dyn CredentialStore,
) -> Json {
    let mut value = auth::account_view(profile);
    let key_present = credentials
        .provider_key_present(&profile.credential_ref)
        .unwrap_or(false);
    let verification = selection::verification_for(app_data, &profile.provider_id, &profile.id);
    if let Json::Object(entries) = &mut value {
        entries.push(("key_present".to_string(), Json::from(key_present)));
        entries.push(("verified".to_string(), Json::from(verification.is_some())));
        entries.push((
            "verification".to_string(),
            verification.unwrap_or(Json::Null),
        ));
    }
    value
}

fn connection_view(
    app_data: &Path,
    provider: &MediaProvider,
    stored: &StoredAccounts,
    credentials: &dyn CredentialStore,
) -> (String, Json, Json) {
    let profiles = stored.accounts_for(provider.id);
    let accounts = Json::Array(
        profiles
            .iter()
            .map(|profile| account_json(app_data, profile, credentials))
            .collect(),
    );
    if profiles.is_empty() {
        if provider.requires_key() {
            return ("disconnected".to_string(), Json::Null, accounts);
        }
        let verified = selection::verification_for(app_data, provider.id, "local");
        let state = if verified.is_some() {
            "connected"
        } else {
            "unverified"
        };
        return (
            state.to_string(),
            Json::object(vec![
                ("id", Json::string("local")),
                ("label", Json::string("Local endpoint")),
                ("auth_kind", Json::string("none")),
                ("verified", Json::from(verified.is_some())),
                ("verification", verified.unwrap_or(Json::Null)),
            ]),
            accounts,
        );
    }
    let selected = match stored.selected_for(provider.id) {
        Ok(Some(profile)) => Some(profile.clone()),
        Ok(None) => None,
        Err(_) => None,
    };
    let Some(profile) = selected else {
        return ("ambiguous".to_string(), Json::Null, accounts);
    };
    let verification = selection::verification_for(app_data, provider.id, &profile.id);
    let state = if verification.is_some() {
        "connected"
    } else {
        "unverified"
    };
    let selected_view = account_json(app_data, &profile, credentials);
    (state.to_string(), selected_view, accounts)
}

fn provider_view(
    app_data: &Path,
    provider: &MediaProvider,
    stored: &StoredAccounts,
    credentials: &dyn CredentialStore,
    detail: bool,
) -> Json {
    let (connection, selected_account, accounts) =
        connection_view(app_data, provider, stored, credentials);
    let mut value = if detail {
        provider.detail_json()
    } else {
        provider.summary_json()
    };
    let configured_endpoint = if provider.endpoint_policy == super::EndpointPolicyKind::Fixed {
        None
    } else {
        selection::endpoint_for(app_data, provider.id)
    };
    let effective_endpoint = configured_endpoint
        .clone()
        .unwrap_or_else(|| provider.api_base.to_string());
    if let Json::Object(entries) = &mut value {
        entries.push(("connection_state".to_string(), Json::string(&connection)));
        entries.push((
            "connected".to_string(),
            Json::from(connection == "connected"),
        ));
        entries.push(("accounts".to_string(), accounts));
        entries.push(("selected_account".to_string(), selected_account));
        entries.push((
            "configured_endpoint".to_string(),
            Json::from(configured_endpoint),
        ));
        entries.push((
            "effective_endpoint".to_string(),
            Json::from(effective_endpoint),
        ));
    }
    value
}

pub fn list(
    app_data: &Path,
    query: &MediaQuery,
    credentials: &dyn CredentialStore,
) -> Result<Json, String> {
    let stored = load_accounts(app_data)?;
    let mut providers = Vec::new();
    let mut connected = 0usize;
    for provider in catalog::all() {
        if !query.matches(provider) {
            continue;
        }
        let view = provider_view(app_data, provider, &stored, credentials, false);
        if view.get("connected").and_then(Json::as_bool) == Some(true) {
            connected += 1;
        }
        providers.push(view);
    }
    let counts = category_counts();
    let selection = selection::load_selection(app_data)?;
    Ok(Json::object(vec![
        ("providers", Json::Array(providers)),
        ("counts", counts),
        ("connected", Json::from(connected)),
        ("selection", selection),
        (
            "roles",
            Json::Array(
                selection::ROLES
                    .iter()
                    .map(|(role, _)| Json::string(*role))
                    .collect(),
            ),
        ),
    ]))
}

fn category_counts() -> Json {
    let mut counts = MediaCategory::ALL
        .iter()
        .map(|category| (category.as_str().to_string(), 0usize))
        .collect::<Vec<_>>();
    for provider in catalog::all() {
        for category in provider.categories {
            if let Some(entry) = counts
                .iter_mut()
                .find(|(name, _)| name == category.as_str())
            {
                entry.1 += 1;
            }
        }
    }
    Json::Object(
        counts
            .into_iter()
            .map(|(name, count)| (name, Json::from(count)))
            .collect(),
    )
}

pub fn detail(
    app_data: &Path,
    provider_id: &str,
    credentials: &dyn CredentialStore,
) -> Result<Json, String> {
    let provider = catalog::find(provider_id)
        .ok_or_else(|| format!("unknown media provider {provider_id}"))?;
    let stored = load_accounts(app_data)?;
    Ok(provider_view(
        app_data,
        provider,
        &stored,
        credentials,
        true,
    ))
}
