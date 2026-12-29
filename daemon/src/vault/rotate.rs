//! Master key rotation: rewrap every record's data key under the active key in
//! the configured key ring and re-MAC the audit chain under that key.

use crate::json::Json;

use super::access::Principal;
use super::error::VaultError;
use super::key::{self, KeyRing};
use super::key_source;
use super::{Vault, store};

impl Vault {
    /// Rewrap all records under the key ring's active key. The operator stages
    /// the new key in `HUTCH_VAULT_KEY_FILE` (ring JSON with old and new keys)
    /// or `HUTCH_VAULT_MASTER_KEY` plus `HUTCH_VAULT_PREVIOUS_MASTER_KEYS`, then
    /// runs this. Old keys must stay in the ring until the command succeeds.
    pub fn rewrap(&self, principal: &Principal) -> Result<Json, VaultError> {
        if !matches!(principal, Principal::User) {
            return Err(VaultError::AccessDenied(
                "only the local operator may rotate the vault key".to_string(),
            ));
        }
        let ring = KeyRing::load(&self.app_data)?;
        self.rewrap_with_ring(principal, ring)
    }

    /// Rewrap every record and re-MAC the audit chain under an explicit key
    /// ring. Old keys must remain in the ring until every envelope is rewrapped.
    pub fn rewrap_with_ring(
        &self,
        principal: &Principal,
        ring: KeyRing,
    ) -> Result<Json, VaultError> {
        if !matches!(principal, Principal::User) {
            return Err(VaultError::AccessDenied(
                "only the local operator may rotate the vault key".to_string(),
            ));
        }
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let entries = super::audit::load_verified(&self.audit_path, &ring)?;
        let mut records = store::load(&self.store_path)?;
        let previous_active = self
            .lock_keys()
            .ring
            .as_ref()
            .map(|ring| ring.active_id().to_string());
        let new_active = ring.active_id().to_string();
        let rewrapped = rewrap_records(&ring, &new_active, &mut records)?;
        if rewrapped > 0 {
            store::save(&self.store_path, &records)?;
        }
        let changed_key = previous_active.as_deref() != Some(new_active.as_str());
        if rewrapped > 0 || changed_key {
            super::audit::rewrite_macs(&self.audit_path, &ring, &entries)?;
            self.audit(
                &ring,
                "rotate",
                &principal.actor(),
                "*",
                None,
                "ok",
                Some(&format!("rewrapped={rewrapped} active={new_active}")),
            )?;
        }
        {
            let mut keys = self.lock_keys();
            keys.ring = Some(ring);
            keys.error = None;
        }
        Ok(Json::object(vec![
            ("rewrapped", Json::from(rewrapped)),
            ("record_count", Json::from(records.len())),
            (
                "previous_active_key_id",
                previous_active.map(Json::string).unwrap_or(Json::Null),
            ),
            ("active_key_id", Json::string(new_active)),
        ]))
    }

    /// Explicit operator key installation: generate a master key and write it
    /// to a key file or the OS keychain. Never writes a key inside app-data.
    pub fn init_key_file(&self, path: &std::path::Path) -> Result<Json, VaultError> {
        if path.starts_with(&self.app_data)
            || path
                .canonicalize()
                .is_ok_and(|p| p.starts_with(&self.app_data))
        {
            return Err(VaultError::KeyUnavailable(
                "the vault key file must not live inside the app-data directory".to_string(),
            ));
        }
        let (key, hex) = key::MasterKey::generate()?;
        key_source::write_key_file(path, &hex)?;
        let id = key.id().to_string();
        Ok(Json::object(vec![
            ("initialized_key_file", Json::from(true)),
            ("active_key_id", Json::string(id)),
            ("key_source", Json::string("key_file")),
        ]))
    }

    pub fn init_keychain(&self) -> Result<Json, VaultError> {
        let (key, hex) = key::MasterKey::generate()?;
        key_source::store_keychain(&hex)?;
        let id = key.id().to_string();
        Ok(Json::object(vec![
            ("stored_in_keychain", Json::from(true)),
            ("active_key_id", Json::string(id)),
            ("key_source", Json::string("os_keychain")),
        ]))
    }
}

fn rewrap_records(
    ring: &KeyRing,
    new_active: &str,
    records: &mut [super::record::SecretRecord],
) -> Result<usize, VaultError> {
    let active = ring.active().ok_or_else(|| {
        VaultError::KeyUnavailable("the vault has no active master key".to_string())
    })?;
    let mut rewrapped = 0usize;
    for record in records.iter_mut() {
        if record.envelope.key_id == new_active {
            continue;
        }
        let old_key = ring.get(&record.envelope.key_id).ok_or_else(|| {
            VaultError::KeyUnavailable(format!(
                "record {} needs previous key {} in the key ring before rewrapping",
                record.id, record.envelope.key_id
            ))
        })?;
        record.envelope = super::crypto::rewrap(
            old_key.bytes(),
            active.bytes(),
            active.id(),
            &record.envelope,
            &record.binding(),
        )?;
        record.updated_at = super::now_unix();
        rewrapped += 1;
    }
    Ok(rewrapped)
}
