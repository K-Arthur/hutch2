//! Pax account linking, entitlement enforcement and end-to-end encrypted sync.
//!
//! The desktop and daemon consume entitlement; they never sell. The account
//! service is the web side and webhooks are its source of truth. Free local
//! use never depends on this module.

pub mod client;
pub mod crypto;
pub mod model;
pub mod store;
pub mod sync;
mod sync_filter;
#[cfg(test)]
mod tests;

use crate::json::Json;
use crate::time::{now_rfc3339, unix_millis};

pub use model::Entitlement;
pub use store::{AccountError, AccountStore, Link};

/// How often the daemon background refresh pulls entitlement from the web.
pub const REFRESH_INTERVAL_SECONDS: u64 = 30;
/// Relay delivery refuses a cached entitlement older than this (fail closed).
pub const MAX_CACHED_AGE_SECONDS: u64 = 60;

impl AccountStore {
    /// Link this computer to a web account and register the desktop with the
    /// household device counters. A refusal leaves the computer unlinked.
    pub fn link_account(
        &self,
        base_url: &str,
        account_id: &str,
        account_token: &str,
        device_id: Option<&str>,
        sync_key: Option<&str>,
    ) -> Result<Json, AccountError> {
        self.load_error()?;
        let base_url = validate_link_text(base_url, "base URL", 2048)?;
        if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
            return Err(AccountError::Invalid(
                "the account URL must be http or https".to_string(),
            ));
        }
        let account_id = validate_link_text(account_id, "account id", 256)?;
        let account_token = validate_link_text(account_token, "account token", 512)?;
        let device_id = match device_id {
            Some(value) => validate_link_text(value, "device id", 128)?,
            None => new_device_id()?,
        };
        let sync_key = match sync_key {
            Some(value) => {
                crypto::normalize_key(value).map_err(AccountError::Invalid)?;
                value.to_ascii_lowercase()
            }
            None => crypto::generate_key_hex().map_err(AccountError::Invalid)?,
        };
        client::register_device(
            &base_url,
            &account_id,
            &account_token,
            "desktop",
            &device_id,
            "This computer",
        )
        .map_err(client_error)?;
        let entitlement = fetch_entitlement(&base_url, &account_id, &account_token)?;
        let link = Link {
            base_url,
            account_id,
            account_token,
            device_id,
            sync_key,
            updated_at: now_unix(),
        };
        self.save_link(link, entitlement)?;
        Ok(self.view())
    }

    /// Refresh the cached entitlement from the accounts service.
    pub fn refresh(&self) -> Result<Json, AccountError> {
        self.load_error()?;
        let Some(link) = self.current_link()? else {
            return Ok(self.view());
        };
        let entitlement = fetch_entitlement(&link.base_url, &link.account_id, &link.account_token)?;
        self.save_entitlement(entitlement)?;
        Ok(self.view())
    }

    /// Refresh and return the entitlement, refusing anything but an active
    /// relay entitlement. Network failure fails closed for relay features.
    pub fn require_relay(&self) -> Result<(Link, Entitlement), AccountError> {
        let Some(link) = self.current_link()? else {
            return Err(AccountError::Required(
                "Relay + Sync needs a Hutch account with an active subscription or trial. Local features and your home network keep working for free.".to_string(),
            ));
        };
        let entitlement = fetch_entitlement(&link.base_url, &link.account_id, &link.account_token)?;
        self.save_entitlement(entitlement.clone())?;
        if !entitlement.relay_enabled {
            return Err(AccountError::Inactive(
                "Relay and Sync is stopped. Renew to use the relay; everything local keeps working.".to_string(),
            ));
        }
        Ok((link, entitlement))
    }

    /// Count a paired phone against the household's phone limit.
    pub fn register_phone(
        &self,
        link: &Link,
        device_id: &str,
        name: &str,
    ) -> Result<Json, AccountError> {
        client::register_device(
            &link.base_url,
            &link.account_id,
            &link.account_token,
            "phone",
            device_id,
            name,
        )
        .map_err(client_error)
    }

    pub fn sync_push(&self) -> Result<Json, AccountError> {
        let (link, entitlement) = self.require_active_sync()?;
        sync::push(self, &link, &entitlement)
    }

    pub fn sync_pull(&self) -> Result<Json, AccountError> {
        let (link, entitlement) = self.require_active_sync()?;
        sync::pull(self, &link, &entitlement)
    }

    fn require_active_sync(&self) -> Result<(Link, Entitlement), AccountError> {
        let Some(link) = self.current_link()? else {
            return Err(AccountError::Required(
                "Encrypted sync needs a Hutch account with Relay + Sync. Local features keep working for free.".to_string(),
            ));
        };
        let entitlement = fetch_entitlement(&link.base_url, &link.account_id, &link.account_token)?;
        self.save_entitlement(entitlement.clone())?;
        if !entitlement.sync_enabled {
            return Err(AccountError::Inactive(
                "Relay + Sync is stopped. Renew to sync; everything local keeps working."
                    .to_string(),
            ));
        }
        Ok((link, entitlement))
    }
}

fn fetch_entitlement(
    base_url: &str,
    account_id: &str,
    token: &str,
) -> Result<Entitlement, AccountError> {
    let response = client::fetch_entitlement(base_url, account_id, token).map_err(client_error)?;
    let value = response.get("entitlement").ok_or_else(|| {
        AccountError::Invalid("the account response has no entitlement".to_string())
    })?;
    Entitlement::parse(value).map_err(AccountError::Invalid)
}

fn client_error(error: client::ClientError) -> AccountError {
    if error.code == "subscription_inactive" {
        return AccountError::Inactive(error.message);
    }
    if error.code == "household_limit_reached" {
        return AccountError::HouseholdLimit(error.message);
    }
    if error.status == 503 {
        return AccountError::Unavailable(error.message);
    }
    if error.status == 401 || error.status == 403 {
        return AccountError::Required(error.message);
    }
    AccountError::Client {
        status: error.status,
        code: error.code,
        message: error.message,
    }
}

fn validate_link_text(value: &str, name: &str, limit: usize) -> Result<String, AccountError> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > limit || trimmed.chars().any(char::is_control) {
        return Err(AccountError::Invalid(format!(
            "the account {name} is malformed"
        )));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

fn new_device_id() -> Result<String, AccountError> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|_| {
        AccountError::Unavailable("the system random source is unavailable".to_string())
    })?;
    Ok(format!("desktop-{}", crypto::encode_hex(&bytes)))
}

pub(crate) fn now_unix() -> u64 {
    let millis = unix_millis();
    u64::try_from(millis / 1000).unwrap_or(0)
}

/// Timestamp helper for the account view metadata (RFC3339 local clock).
pub fn synced_at() -> String {
    now_rfc3339()
}
