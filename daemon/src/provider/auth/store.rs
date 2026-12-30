//! Versioned account-profile storage under `<app-data>/accounts/profiles.json`.
//! Profiles hold only references and metadata; no secret value is persisted.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;
use crate::time::unix_millis;
use crate::versions::ACCOUNTS_SCHEMA_VERSION;

use super::super::types::ProviderInfo;
use super::profile::{AccountProfile, AuthKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredAccounts {
    pub contract_version: String,
    pub accounts: Vec<AccountProfile>,
}

impl Default for StoredAccounts {
    fn default() -> Self {
        Self {
            contract_version: ACCOUNTS_SCHEMA_VERSION.to_string(),
            accounts: Vec::new(),
        }
    }
}

pub fn store_path(app_data: &Path) -> PathBuf {
    app_data.join("accounts").join("profiles.json")
}

pub fn now_seconds() -> u64 {
    u64::try_from(unix_millis() / 1000).unwrap_or(u64::MAX)
}

pub fn load(app_data: &Path) -> Result<StoredAccounts, String> {
    let file = store_path(app_data);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(StoredAccounts::default());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", file.display())),
    };
    parse(
        &json::parse(&text)
            .map_err(|error| format!("invalid JSON in {}: {error}", file.display()))?,
    )
}

fn parse(value: &Json) -> Result<StoredAccounts, String> {
    let entries = value
        .as_object()
        .ok_or_else(|| "accounts store must be an object".to_string())?;
    for (key, _) in entries {
        if !matches!(key.as_str(), "contract_version" | "accounts") {
            return Err(format!("accounts store has unknown field {key}"));
        }
    }
    let version = value
        .get("contract_version")
        .and_then(Json::as_str)
        .ok_or_else(|| "accounts store: contract_version must be a string".to_string())?;
    if version != ACCOUNTS_SCHEMA_VERSION {
        return Err(format!(
            "accounts store: contract_version {version} is not supported (expected {ACCOUNTS_SCHEMA_VERSION})"
        ));
    }
    let accounts = match value.get("accounts") {
        Some(Json::Array(items)) => items
            .iter()
            .enumerate()
            .map(|(index, item)| AccountProfile::from_json(item, &format!("accounts[{index}]")))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err("accounts store: accounts must be an array".to_string()),
        None => Vec::new(),
    };
    let stored = StoredAccounts {
        contract_version: version.to_string(),
        accounts,
    };
    validate(&stored)?;
    Ok(stored)
}

fn validate(stored: &StoredAccounts) -> Result<(), String> {
    let mut keys = std::collections::BTreeSet::new();
    let mut selected = std::collections::BTreeSet::new();
    for account in &stored.accounts {
        account.validate()?;
        if !keys.insert((account.provider_id.clone(), account.id.clone())) {
            return Err(format!(
                "accounts store has duplicate account {} for {}",
                account.id, account.provider_id
            ));
        }
        if account.selected && !selected.insert(account.provider_id.clone()) {
            return Err(format!(
                "accounts store selects more than one account for {}",
                account.provider_id
            ));
        }
    }
    Ok(())
}

pub fn save(app_data: &Path, stored: &StoredAccounts) -> Result<(), String> {
    if stored.contract_version != ACCOUNTS_SCHEMA_VERSION {
        return Err(format!(
            "accounts store: contract_version {} is not supported (expected {ACCOUNTS_SCHEMA_VERSION})",
            stored.contract_version
        ));
    }
    validate(stored)?;
    let value = Json::object(vec![
        ("contract_version", Json::string(&stored.contract_version)),
        (
            "accounts",
            Json::Array(
                stored
                    .accounts
                    .iter()
                    .map(AccountProfile::to_json)
                    .collect(),
            ),
        ),
    ]);
    let file = store_path(app_data);
    paths::write_atomic(&file, &format!("{value}\n"))
        .map_err(|error| format!("cannot write {}: {error}", file.display()))
}

/// Load profiles, migrating legacy provider records into default profiles on
/// first use. Migration never copies or rewrites a credential value.
pub fn load_or_migrate(
    app_data: &Path,
    providers: &[ProviderInfo],
) -> Result<StoredAccounts, String> {
    if store_path(app_data).exists() {
        return load(app_data);
    }
    let stored = legacy_profiles(providers);
    if !stored.accounts.is_empty() {
        save(app_data, &stored)?;
    }
    Ok(stored)
}

fn legacy_profiles(providers: &[ProviderInfo]) -> StoredAccounts {
    let now = now_seconds();
    let accounts = providers
        .iter()
        .map(|provider| AccountProfile {
            id: "default".to_string(),
            provider_id: provider.id.clone(),
            label: if provider.display_name.trim().is_empty() {
                provider.id.clone()
            } else {
                provider.display_name.clone()
            },
            auth_kind: AuthKind::from_auth_method(provider.auth.method),
            credential_ref: provider.auth.credential_ref.clone(),
            account_identifier: None,
            scopes: Vec::new(),
            expires_at: None,
            created_at: now,
            updated_at: now,
            selected: true,
        })
        .collect();
    StoredAccounts {
        contract_version: ACCOUNTS_SCHEMA_VERSION.to_string(),
        accounts,
    }
}

impl StoredAccounts {
    pub fn accounts_for(&self, provider_id: &str) -> Vec<&AccountProfile> {
        self.accounts
            .iter()
            .filter(|account| account.provider_id == provider_id)
            .collect()
    }

    /// The selected account or an unambiguous single account; an ambiguous
    /// provider is an explicit error rather than a silent fallback.
    pub fn selected_for(&self, provider_id: &str) -> Result<Option<&AccountProfile>, String> {
        let accounts: Vec<&AccountProfile> = self.accounts_for(provider_id);
        if accounts.is_empty() {
            return Ok(None);
        }
        if let Some(selected) = accounts.iter().find(|account| account.selected) {
            return Ok(Some(*selected));
        }
        if accounts.len() == 1 {
            return Ok(Some(accounts[0]));
        }
        Err(format!(
            "provider {provider_id} has {} accounts and none is selected; select one with POST /v1/providers/{provider_id}/accounts/select",
            accounts.len()
        ))
    }
}

pub fn upsert(
    mut stored: StoredAccounts,
    mut profile: AccountProfile,
) -> Result<StoredAccounts, String> {
    profile.validate()?;
    let now = now_seconds();
    if profile.created_at == 0 {
        profile.created_at = now;
    }
    profile.updated_at = now;
    let provider_id = profile.provider_id.clone();
    let account_id = profile.id.clone();
    if let Some(existing) = stored
        .accounts
        .iter_mut()
        .find(|item| item.provider_id == provider_id && item.id == account_id)
    {
        profile.created_at = existing.created_at;
        profile.selected |= existing.selected;
        *existing = profile;
    } else {
        stored.accounts.push(profile);
    }
    let target_selected = stored
        .accounts
        .iter()
        .find(|item| item.provider_id == provider_id && item.id == account_id)
        .is_some_and(|item| item.selected);
    if target_selected {
        for account in &mut stored.accounts {
            if account.provider_id == provider_id {
                account.selected = account.id == account_id;
            }
        }
    }
    validate(&stored)?;
    Ok(stored)
}

pub fn select(
    mut stored: StoredAccounts,
    provider_id: &str,
    account_id: &str,
) -> Result<StoredAccounts, String> {
    let mut found = false;
    for account in &mut stored.accounts {
        if account.provider_id == provider_id && account.id == account_id {
            account.selected = true;
            account.updated_at = now_seconds();
            found = true;
        } else if account.provider_id == provider_id {
            account.selected = false;
        }
    }
    if !found {
        return Err(format!(
            "provider {provider_id} has no account {account_id}"
        ));
    }
    validate(&stored)?;
    Ok(stored)
}

pub fn remove(
    mut stored: StoredAccounts,
    provider_id: &str,
    account_id: &str,
) -> Result<(StoredAccounts, Option<AccountProfile>), String> {
    let before = stored.accounts.len();
    let mut removed = None;
    stored.accounts.retain(|account| {
        if account.provider_id == provider_id && account.id == account_id {
            removed = Some(account.clone());
            false
        } else {
            true
        }
    });
    if stored.accounts.len() == before {
        return Err(format!(
            "provider {provider_id} has no account {account_id}"
        ));
    }
    validate(&stored)?;
    Ok((stored, removed))
}

pub fn credential_ref_shared(
    stored: &StoredAccounts,
    reference: &str,
    except: (&str, &str),
) -> bool {
    stored.accounts.iter().any(|account| {
        account.credential_ref == reference
            && !(account.provider_id == except.0 && account.id == except.1)
    })
}
