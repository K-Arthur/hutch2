//! Credential resolution for account profiles.
//!
//! Resolution is explicit about the authentication kind: API keys, plan keys
//! and environment credentials can yield the provider API secret; OAuth token
//! bundles, provider-managed CLI sessions and cloud identity are distinct
//! materials and are never silently treated as an API key.

use std::path::Path;

use crate::json::Json;

use super::super::credentials::CredentialStore;
use super::super::types::{AuthMethod, ProviderInfo};
use super::profile::{AccountProfile, AuthKind, CredentialState, profile_state};
use super::store::{self, StoredAccounts, now_seconds};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountMaterial {
    ApiSecret(String),
    TokenBundle(String),
    ProviderManaged,
    NoneAuth,
}

pub struct RemovedAccount {
    pub profile: AccountProfile,
    pub credential_removed: bool,
    pub credential_shared: bool,
    pub external_reference: bool,
}

/// Reference for a new account-scoped provider key slot.
pub fn account_credential_ref(provider_id: &str, account_id: &str) -> String {
    format!(
        "keychain:{}/{}/{}",
        crate::setup::catalog::keychain_service(),
        provider_id,
        account_id
    )
}

/// Check profile expiry before resolving. An expired profile is not usable
/// until refreshed or replaced.
pub fn ensure_not_expired(profile: &AccountProfile, now: u64) -> Result<(), String> {
    if let Some(expires) = profile.expires_at
        && expires <= now
    {
        return Err(format!(
            "credential for provider {} account {} expired at {}; sign in or replace the key",
            profile.provider_id, profile.id, expires
        ));
    }
    Ok(())
}

pub fn resolve_account_material(
    profile: &AccountProfile,
    credentials: &dyn CredentialStore,
) -> Result<AccountMaterial, String> {
    ensure_not_expired(profile, now_seconds())?;
    match profile.auth_kind {
        AuthKind::ApiKey | AuthKind::Environment => credentials
            .provider_key_resolve(&profile.credential_ref)
            .map(AccountMaterial::ApiSecret),
        AuthKind::PlanKey => credentials
            .plan_key_resolve(&profile.credential_ref)
            .map(AccountMaterial::ApiSecret),
        AuthKind::OAuth => credentials
            .chatgpt_tokens_resolve(&profile.credential_ref)
            .map(AccountMaterial::TokenBundle),
        AuthKind::CliSession | AuthKind::CloudIdentity => Ok(AccountMaterial::ProviderManaged),
        AuthKind::None => Ok(AccountMaterial::NoneAuth),
    }
}

/// Resolve only the API secret the direct router can send. Non-API auth
/// methods fail closed with a plain reason.
pub fn resolve_account_api_secret(
    profile: &AccountProfile,
    credentials: &dyn CredentialStore,
) -> Result<Option<String>, String> {
    ensure_not_expired(profile, now_seconds())?;
    match profile.auth_kind {
        AuthKind::ApiKey | AuthKind::Environment => credentials
            .provider_key_resolve(&profile.credential_ref)
            .map(Some),
        AuthKind::PlanKey => credentials
            .plan_key_resolve(&profile.credential_ref)
            .map(Some),
        AuthKind::None => Ok(None),
        AuthKind::OAuth => Err(format!(
            "provider {} uses OAuth authentication; its token bundle is not an API key",
            profile.provider_id
        )),
        AuthKind::CliSession => Err(format!(
            "provider {} uses provider-owned CLI authentication; a CLI login is not an API key",
            profile.provider_id
        )),
        AuthKind::CloudIdentity => Err(format!(
            "provider {} uses cloud identity authentication; it is not an API key",
            profile.provider_id
        )),
    }
}

/// Resolve the secret for the provider's selected account, falling back to
/// the legacy provider record only when no account profile exists. Existing
/// installations keep their stored credential reference unchanged.
pub fn resolve_provider_secret(
    app_data: &Path,
    provider: &ProviderInfo,
    credentials: &dyn CredentialStore,
) -> Result<Option<String>, String> {
    let stored = store::load(app_data)?;
    if let Some(profile) = stored.selected_for(&provider.id)? {
        return resolve_account_api_secret(profile, credentials);
    }
    resolve_legacy_secret(provider, credentials)
}

pub fn resolve_legacy_secret(
    provider: &ProviderInfo,
    credentials: &dyn CredentialStore,
) -> Result<Option<String>, String> {
    match provider.auth.method {
        AuthMethod::None => Ok(None),
        AuthMethod::OAuth => Err(format!(
            "provider {} uses OAuth authentication, which is not an API key",
            provider.id
        )),
        AuthMethod::ApiKey => credentials
            .provider_key_resolve(&provider.auth.credential_ref)
            .map(Some),
    }
}

/// Upsert a metadata-only profile for a connected provider and mark it
/// selected. Used by setup, plan-key and OAuth connect paths.
#[allow(clippy::too_many_arguments)]
pub fn record_connected_account(
    app_data: &Path,
    provider_id: &str,
    account_id: Option<&str>,
    label: Option<&str>,
    auth_kind: AuthKind,
    credential_ref: &str,
    account_identifier: Option<String>,
    expires_at: Option<u64>,
) -> Result<AccountProfile, String> {
    let stored = store::load_or_migrate(app_data, &[])?;
    let id = account_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("default")
        .to_string();
    let existing = stored
        .accounts
        .iter()
        .find(|account| account.provider_id == provider_id && account.id == id);
    let now = now_seconds();
    let profile = AccountProfile {
        id: id.clone(),
        provider_id: provider_id.to_string(),
        label: label
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| existing.map(|item| item.label.clone()))
            .unwrap_or_else(|| provider_id.to_string()),
        auth_kind,
        credential_ref: credential_ref.to_string(),
        account_identifier: account_identifier
            .or_else(|| existing.and_then(|item| item.account_identifier.clone())),
        scopes: existing.map(|item| item.scopes.clone()).unwrap_or_default(),
        expires_at,
        created_at: now,
        updated_at: now,
        selected: true,
    };
    let stored = store::upsert(stored, profile.clone())?;
    store::save(app_data, &stored)?;
    Ok(profile)
}

/// Select one account for a provider after validating it exists.
pub fn select_account(
    app_data: &Path,
    provider_id: &str,
    account_id: &str,
) -> Result<StoredAccounts, String> {
    let stored = store::load(app_data)?;
    let stored = store::select(stored, provider_id, account_id)?;
    store::save(app_data, &stored)?;
    Ok(stored)
}

/// Remove an account profile and its credential slot when no other profile
/// shares the reference. A failed keychain removal leaves metadata intact.
pub fn remove_account(
    app_data: &Path,
    provider_id: &str,
    account_id: &str,
    credentials: &dyn CredentialStore,
) -> Result<RemovedAccount, String> {
    let stored = store::load(app_data)?;
    let profile = stored
        .accounts
        .iter()
        .find(|account| account.provider_id == provider_id && account.id == account_id)
        .cloned()
        .ok_or_else(|| format!("provider {provider_id} has no account {account_id}"))?;
    let shared =
        store::credential_ref_shared(&stored, &profile.credential_ref, (provider_id, account_id));
    let external = profile.credential_ref.starts_with("env:");
    let mut removed = false;
    if !shared {
        removed = remove_profile_secret(&profile, credentials)?;
    }
    let (stored, _) = store::remove(stored, provider_id, account_id)?;
    store::save(app_data, &stored)?;
    Ok(RemovedAccount {
        profile,
        credential_removed: removed,
        credential_shared: shared,
        external_reference: external,
    })
}

fn remove_profile_secret(
    profile: &AccountProfile,
    credentials: &dyn CredentialStore,
) -> Result<bool, String> {
    if profile.credential_ref.starts_with("env:") {
        return Ok(false);
    }
    match profile.auth_kind {
        AuthKind::ApiKey | AuthKind::Environment => credentials
            .provider_key_remove(&profile.credential_ref)
            .map_err(|error| format!("credential {error}")),
        AuthKind::PlanKey => credentials.plan_key_remove(&profile.credential_ref),
        AuthKind::OAuth => credentials
            .chatgpt_tokens_remove(&profile.credential_ref)
            .map_err(|error| format!("credential {error}")),
        AuthKind::CliSession | AuthKind::CloudIdentity | AuthKind::None => Ok(false),
    }
}

/// JSON view of an account profile: references only, never a secret value.
pub fn account_view(profile: &AccountProfile) -> Json {
    let mut value = profile.to_json();
    let state = profile_state(profile, now_seconds());
    if let Json::Object(entries) = &mut value {
        entries.push(("credential_state".to_string(), Json::string(state.as_str())));
    }
    value
}

pub fn accounts_view(stored: &StoredAccounts, provider_id: &str) -> Json {
    let accounts: Vec<Json> = stored
        .accounts_for(provider_id)
        .into_iter()
        .map(account_view)
        .collect();
    Json::object(vec![
        ("provider", Json::string(provider_id)),
        ("accounts", Json::Array(accounts)),
    ])
}

pub fn state_for(profile: &AccountProfile) -> CredentialState {
    profile_state(profile, now_seconds())
}
