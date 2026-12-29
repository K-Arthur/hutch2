//! Master key handling and the explicit key ring used for Vault rotation.
//!
//! Precedence (highest first): `HUTCH_VAULT_MASTER_KEY` plus
//! `HUTCH_VAULT_PREVIOUS_MASTER_KEYS`; `HUTCH_VAULT_KEY_FILE` (a 64-hex key or
//! a JSON key ring); the OS keychain (`secret-tool`). A key file inside the
//! app-data directory is refused because the only copy of the master key must
//! not sit beside the encrypted store. Missing keys are an explicit error and
//! never trigger silent generation.

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::{self, Json};

use super::crypto::{encode_hex, parse_key_hex};
use super::error::VaultError;
use super::key_source;

pub const KEY_RING_VERSION: &str = crate::versions::VAULT_KEY_RING_VERSION;
pub const KEYCHAIN_SERVICE: &str = "hutch";
pub const KEYCHAIN_PROVIDER: &str = "vault-master";
pub(super) const KEY_BYTES: usize = 32;

/// One 256-bit master key with a stable identifier derived from its
/// fingerprint. Bytes are wiped on drop as best-effort hygiene.
pub struct MasterKey {
    bytes: [u8; KEY_BYTES],
    id: String,
}

impl MasterKey {
    pub fn from_hex(hex: &str) -> Result<Self, VaultError> {
        let bytes = parse_key_hex(hex)?;
        let id = key_id(&bytes);
        Ok(Self { bytes, id })
    }

    pub fn generate() -> Result<(Self, String), VaultError> {
        let mut bytes = [0u8; KEY_BYTES];
        getrandom::fill(&mut bytes).map_err(|_| {
            VaultError::KeyUnavailable("the system random source is unavailable".to_string())
        })?;
        let id = key_id(&bytes);
        let hex = encode_hex(&bytes);
        Ok((Self { bytes, id }, hex))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.bytes
    }
}

impl Drop for MasterKey {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}

pub fn key_id(bytes: &[u8; KEY_BYTES]) -> String {
    let digest = crate::sha256::sha256_hex(bytes);
    format!("mk-{}", &digest[..12])
}

/// The active key plus any previous keys kept for staged rotation and old
/// audit-log entries.
pub struct KeyRing {
    pub(super) active_id: String,
    pub(super) keys: BTreeMap<String, MasterKey>,
    pub(super) source: String,
}

impl KeyRing {
    pub fn load(app_data: &Path) -> Result<Self, VaultError> {
        if let Some(primary) = non_empty_env("HUTCH_VAULT_MASTER_KEY") {
            return Self::from_env(&primary);
        }
        if let Some(path) = non_empty_env("HUTCH_VAULT_KEY_FILE") {
            return key_source::load_key_file(app_data, Path::new(&path));
        }
        match key_source::lookup_keychain()? {
            Some(hex) => Self::single(&hex, "os_keychain"),
            None => Err(key_unavailable()),
        }
    }

    /// Build a single-key ring from a supplied 64-hex master key. Used for
    /// explicit embedding and tests; production paths load from a key source.
    pub fn from_master_hex(hex: &str) -> Result<Self, VaultError> {
        Self::single(hex, "supplied")
    }

    /// Build a staged rotation ring: `active_hex` becomes the active key and
    /// every previous key stays available for unwrapping old envelopes.
    pub fn from_keys_hex(active_hex: &str, previous_hex: &[&str]) -> Result<Self, VaultError> {
        let mut ring = Self::single(active_hex, "supplied")?;
        for hex in previous_hex {
            let key = MasterKey::from_hex(hex)?;
            ring.keys.insert(key.id().to_string(), key);
        }
        Ok(ring)
    }

    fn single(hex: &str, source: &str) -> Result<Self, VaultError> {
        let active = MasterKey::from_hex(hex)?;
        let active_id = active.id().to_string();
        let mut keys = BTreeMap::new();
        keys.insert(active_id.clone(), active);
        Ok(Self {
            active_id,
            keys,
            source: source.to_string(),
        })
    }

    fn from_env(primary: &str) -> Result<Self, VaultError> {
        let mut ring = Self::single(primary, "environment")?;
        if let Ok(previous) = std::env::var("HUTCH_VAULT_PREVIOUS_MASTER_KEYS") {
            for raw in previous.split(',') {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let key = MasterKey::from_hex(trimmed)?;
                ring.keys.insert(key.id().to_string(), key);
            }
        }
        Ok(ring)
    }

    pub(super) fn from_key_ring_json(text: &str) -> Result<Self, VaultError> {
        let value = json::parse(text).map_err(|_| {
            VaultError::KeyUnavailable("the vault key file is not valid JSON".to_string())
        })?;
        if value.get("version").and_then(Json::as_str) != Some(KEY_RING_VERSION) {
            return Err(VaultError::KeyUnavailable(
                "the vault key ring version is not supported".to_string(),
            ));
        }
        let active = value.get("active").and_then(Json::as_str).ok_or_else(|| {
            VaultError::KeyUnavailable("the vault key ring has no active key".to_string())
        })?;
        let entries = value.get("keys").and_then(Json::as_object).ok_or_else(|| {
            VaultError::KeyUnavailable("the vault key ring has no keys".to_string())
        })?;
        let mut keys = BTreeMap::new();
        for (id, value) in entries {
            let hex = value.as_str().ok_or_else(|| {
                VaultError::KeyUnavailable(
                    "the vault key ring contains a non-string key".to_string(),
                )
            })?;
            let key = MasterKey::from_hex(hex)?;
            if key.id() != id {
                return Err(VaultError::KeyUnavailable(format!(
                    "vault key ring entry {id} does not match its key fingerprint"
                )));
            }
            keys.insert(id.clone(), key);
        }
        if !keys.contains_key(active) {
            return Err(VaultError::KeyUnavailable(format!(
                "the vault key ring names active key {active} but does not contain it"
            )));
        }
        Ok(Self {
            active_id: active.to_string(),
            keys,
            source: "key_file".to_string(),
        })
    }

    pub fn active(&self) -> Option<&MasterKey> {
        self.keys.get(&self.active_id)
    }

    pub fn active_id(&self) -> &str {
        &self.active_id
    }

    pub fn get(&self, id: &str) -> Option<&MasterKey> {
        self.keys.get(id)
    }

    pub fn ids(&self) -> Vec<String> {
        self.keys.keys().cloned().collect()
    }

    pub fn source(&self) -> &str {
        &self.source
    }
}

pub(super) fn key_unavailable() -> VaultError {
    VaultError::KeyUnavailable(
        "the vault master key is not configured: set HUTCH_VAULT_MASTER_KEY, HUTCH_VAULT_KEY_FILE \
         (outside app-data, 0600), or store it in the OS keychain with `hutch-daemon vault init`"
            .to_string(),
    )
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
