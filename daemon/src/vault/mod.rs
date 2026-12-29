//! Vault: authenticated secret storage, key ring, audit chain, capabilities and
//! access control for the local Hutch daemon.

mod access;
mod audit;
mod capability;
mod crypto;
mod error;
mod key;
mod key_source;
mod record;
mod record_ops;
mod record_validate;
mod resolve;
mod resolver;
mod rotate;
mod secret_ref;
mod service_ops;
mod store;

pub use access::{Principal, SecretAction};
pub use capability::Capability;
pub use error::VaultError;
pub use key::KeyRing;
pub use record::{Grant, Owner, SecretKind, SecretRecord};
pub use record_ops::{CreateInput, ExpiryUpdate, UpdateInput};
pub use resolver::{ResolveRequest, ResolvedSecret, SecretResolver, SecretSource};
pub use secret_ref::{SecretRef, parse_vault_reference};

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::json::Json;

pub(super) struct KeyState {
    ring: Option<key::KeyRing>,
    error: Option<String>,
}

/// The Vault domain. Opening it never generates a key: a missing key on a
/// non-empty store is an error, and a missing key on an empty folder leaves
/// the vault uninitialized until the operator supplies one.
pub struct Vault {
    pub(super) app_data: PathBuf,
    pub(super) store_path: PathBuf,
    pub(super) audit_path: PathBuf,
    pub(super) keys: Mutex<KeyState>,
    pub(super) operations: Mutex<()>,
    pub(super) capabilities: capability::CapabilityRegistry,
}

impl Vault {
    pub fn open(app_data: &Path) -> Result<Self, VaultError> {
        let store_path = store::store_path(app_data);
        let audit_path = store::audit_path(app_data);
        store::load(&store_path)?;
        let key_state = match key::KeyRing::load(app_data) {
            Ok(ring) => {
                audit::load_verified(&audit_path, &ring)?;
                KeyState {
                    ring: Some(ring),
                    error: None,
                }
            }
            Err(error) => KeyState {
                ring: None,
                error: Some(error.to_string()),
            },
        };
        Ok(Self {
            app_data: app_data.to_path_buf(),
            store_path,
            audit_path,
            keys: Mutex::new(key_state),
            operations: Mutex::new(()),
            capabilities: capability::CapabilityRegistry::new(),
        })
    }

    /// Open the Vault with a single explicit master key. Production callers use
    /// `open` and a configured key source; this exists for explicit embedding
    /// and tests that already hold the key material.
    pub fn open_with_master(app_data: &Path, master_key_hex: &str) -> Result<Self, VaultError> {
        let store_path = store::store_path(app_data);
        let audit_path = store::audit_path(app_data);
        store::load(&store_path)?;
        let ring = key::KeyRing::from_master_hex(master_key_hex)?;
        audit::load_verified(&audit_path, &ring)?;
        Ok(Self {
            app_data: app_data.to_path_buf(),
            store_path,
            audit_path,
            keys: Mutex::new(KeyState {
                ring: Some(ring),
                error: None,
            }),
            operations: Mutex::new(()),
            capabilities: capability::CapabilityRegistry::new(),
        })
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    /// Reload the key ring from its configured source (for staged rotation or
    /// a key-file update). Existing state is kept if the reload fails.
    pub fn reload_keys(&self) -> Result<Json, VaultError> {
        let _op = self.lock_ops();
        let ring = key::KeyRing::load(&self.app_data)?;
        audit::load_verified(&self.audit_path, &ring)?;
        let mut keys = self.lock_keys();
        keys.ring = Some(ring);
        keys.error = None;
        Ok(self.status_view(&keys))
    }

    pub fn status(&self) -> Result<Json, VaultError> {
        let _op = self.lock_ops();
        let keys = self.lock_keys();
        Ok(self.status_view(&keys))
    }

    fn status_view(&self, keys: &KeyState) -> Json {
        let records = store::load(&self.store_path).unwrap_or_default();
        let revoked = records.iter().filter(|record| record.revoked).count();
        let (key_present, active_key_id, key_ids, key_source, key_error) = match &keys.ring {
            Some(ring) => (
                true,
                Json::string(ring.active_id()),
                Json::Array(ring.ids().into_iter().map(Json::string).collect()),
                Json::string(ring.source()),
                Json::Null,
            ),
            None => (
                false,
                Json::Null,
                Json::Array(Vec::new()),
                Json::Null,
                keys.error
                    .as_deref()
                    .map(Json::string)
                    .unwrap_or(Json::Null),
            ),
        };
        let audit_entries = match &keys.ring {
            Some(ring) => audit::load_verified(&self.audit_path, ring)
                .map(|entries| entries.len())
                .unwrap_or(0),
            None => 0,
        };
        Json::object(vec![
            ("store_version", Json::string(record::STORE_VERSION)),
            (
                "initialized",
                Json::from(!records.is_empty() || self.store_path.exists()),
            ),
            ("key_present", Json::from(key_present)),
            ("active_key_id", active_key_id),
            ("key_ids", key_ids),
            ("key_source", key_source),
            ("key_error", key_error),
            ("record_count", Json::from(records.len())),
            ("revoked_count", Json::from(revoked)),
            ("audit_entries", Json::from(audit_entries)),
            ("audit_verified", Json::from(keys.ring.is_some())),
            ("cipher", Json::string("XChaCha20-Poly1305")),
            ("envelope_version", Json::from(crypto::ENVELOPE_VERSION)),
            ("kdf", Json::string("HKDF-SHA256")),
            ("capability_count", Json::from(self.capabilities.count())),
        ])
    }

    pub fn list(&self, principal: &Principal) -> Result<Vec<Json>, VaultError> {
        if !access::can_list_metadata(principal) {
            return Err(VaultError::AccessDenied(
                "only the local operator may list vault metadata".to_string(),
            ));
        }
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let mut records = store::load(&self.store_path)?;
        records.sort_by(|left, right| left.id.cmp(&right.id));
        self.audit(
            ring,
            "metadata_list",
            &principal.actor(),
            "*",
            None,
            "ok",
            None,
        )?;
        Ok(records.iter().map(SecretRecord::view).collect())
    }

    pub fn get(&self, principal: &Principal, id: &str) -> Result<Json, VaultError> {
        if !access::can_list_metadata(principal) {
            return Err(VaultError::AccessDenied(
                "only the local operator may view vault metadata".to_string(),
            ));
        }
        record::validate_id(id)?;
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let records = store::load(&self.store_path)?;
        let record = records
            .iter()
            .find(|record| record.id == id)
            .ok_or_else(|| VaultError::NotFound("vault record not found".to_string()))?;
        self.audit(
            ring,
            "metadata_view",
            &principal.actor(),
            id,
            Some(record.revision),
            "ok",
            None,
        )?;
        Ok(record.view())
    }

    pub fn mint_capability(
        &self,
        principal: Principal,
        references: &[String],
        ttl_seconds: u64,
        label: Option<&str>,
    ) -> Result<Capability, VaultError> {
        self.capabilities
            .mint(principal, references, ttl_seconds, now_unix(), label)
    }

    pub fn revoke_capability(&self, id: &str) -> bool {
        self.capabilities.revoke(id)
    }

    pub fn revoke_run_capabilities(&self, run_id: &str) -> usize {
        self.capabilities.revoke_run(run_id)
    }

    pub fn revoke_bot_capabilities(&self, bot_id: &str) -> usize {
        self.capabilities.revoke_bot(bot_id)
    }

    pub fn revoke_all_capabilities(&self) -> usize {
        self.capabilities.revoke_all()
    }

    pub fn capability_allows(&self, id: &str, principal: &Principal, reference: &str) -> bool {
        self.capabilities
            .authorize(id, principal, reference, now_unix())
    }

    pub fn capabilities_view(&self) -> Json {
        let items = self
            .capabilities
            .list(now_unix())
            .into_iter()
            .map(|capability| {
                Json::object(vec![
                    ("id", Json::string(capability.id)),
                    ("principal", Json::string(capability.principal.actor())),
                    (
                        "allowed_refs",
                        Json::Array(capability.allowed_refs.iter().map(Json::string).collect()),
                    ),
                    ("expires_at", Json::from(capability.expires_at)),
                    (
                        "label",
                        capability.label.map(Json::string).unwrap_or(Json::Null),
                    ),
                ])
            })
            .collect();
        Json::object(vec![("capabilities", Json::Array(items))])
    }

    pub(super) fn lock_ops(&self) -> MutexGuard<'_, ()> {
        self.operations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn lock_keys(&self) -> MutexGuard<'_, KeyState> {
        self.keys
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn audit(
        &self,
        ring: &key::KeyRing,
        action: &str,
        actor: &str,
        record: &str,
        revision: Option<u64>,
        outcome: &str,
        detail: Option<&str>,
    ) -> Result<(), VaultError> {
        let safe_detail = detail.map(sanitize_detail);
        audit::append(
            &self.app_data,
            &self.audit_path,
            ring,
            audit::AuditEvent {
                action,
                actor,
                record,
                revision,
                outcome,
                detail: safe_detail.as_deref(),
            },
        )
        .map(|_| ())
    }
}

pub(super) fn require_ring(keys: &KeyState) -> Result<&key::KeyRing, VaultError> {
    keys.ring.as_ref().ok_or_else(|| {
        VaultError::KeyUnavailable(
            keys.error
                .clone()
                .unwrap_or_else(|| "the vault master key is not configured".to_string()),
        )
    })
}

pub(super) fn now_unix() -> u64 {
    u64::try_from(crate::time::unix_millis() / 1000).unwrap_or(0)
}

fn sanitize_detail(detail: &str) -> String {
    detail
        .chars()
        .filter(|ch| !ch.is_control())
        .take(120)
        .collect()
}
