//! Account-scoped authentication profiles, credential resolution, expiry and
//! refresh serialization. Secrets remain in the credential store; this module
//! records only references and non-secret identity facts.

mod profile;
mod refresh;
mod resolve;
mod store;

pub use profile::{AccountProfile, AuthKind, CredentialState, profile_state, validate_account_id};
pub use refresh::{RefreshGate, is_expired, needs_refresh, refresh_margin_seconds};
pub use resolve::{
    AccountMaterial, RemovedAccount, account_credential_ref, account_view, accounts_view,
    ensure_not_expired, record_connected_account, remove_account, resolve_account_api_secret,
    resolve_account_material, resolve_legacy_secret, resolve_provider_secret, select_account,
    state_for,
};
pub use store::{
    StoredAccounts, credential_ref_shared, load as load_accounts, load_or_migrate, now_seconds,
    store_path as accounts_path, upsert as upsert_account,
};

/// Validate and save a stored accounts document (used by account routes/tests).
pub fn save_accounts(app_data: &std::path::Path, stored: &StoredAccounts) -> Result<(), String> {
    store::save(app_data, stored)
}

/// Replace or add a metadata profile directly. Credentials are never stored
/// through this function.
pub fn upsert_profile(
    app_data: &std::path::Path,
    profile: AccountProfile,
) -> Result<StoredAccounts, String> {
    let stored = store::load(app_data)?;
    let stored = store::upsert(stored, profile)?;
    store::save(app_data, &stored)?;
    Ok(stored)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
