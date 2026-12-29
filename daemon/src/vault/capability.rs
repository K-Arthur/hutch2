//! Short-lived, revocable Vault resolution capabilities. A bot run or named
//! internal service receives a capability handle instead of Vault plaintext;
//! the handle names the allowed references, the bound principal and an expiry.
//! Revoking the handle or the run stops resolution immediately.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use super::access::Principal;
use super::crypto;
use super::error::VaultError;
use super::secret_ref::SecretRef;

const MAX_TTL_SECONDS: u64 = 24 * 60 * 60;
const MAX_CAPABILITIES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capability {
    pub id: String,
    pub principal: Principal,
    pub allowed_refs: Vec<String>,
    pub expires_at: u64,
    pub label: Option<String>,
}

#[derive(Default)]
pub struct CapabilityRegistry {
    inner: Mutex<HashMap<String, Capability>>,
}

impl CapabilityRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mint(
        &self,
        principal: Principal,
        references: &[String],
        ttl_seconds: u64,
        now: u64,
        label: Option<&str>,
    ) -> Result<Capability, VaultError> {
        if matches!(principal, Principal::User) {
            return Err(VaultError::Invalid(
                "the local user does not need a capability".to_string(),
            ));
        }
        if ttl_seconds == 0 || ttl_seconds > MAX_TTL_SECONDS {
            return Err(VaultError::Invalid(format!(
                "capability lifetime must be 1-{MAX_TTL_SECONDS} seconds"
            )));
        }
        let mut normalized = Vec::new();
        for reference in references {
            let canonical = SecretRef::parse(reference)?.canonical();
            if !normalized.contains(&canonical) {
                normalized.push(canonical);
            }
        }
        if normalized.is_empty() {
            return Err(VaultError::Invalid(
                "a capability needs at least one allowed reference".to_string(),
            ));
        }
        let mut id_bytes = [0u8; 16];
        getrandom::fill(&mut id_bytes).map_err(|_| {
            VaultError::KeyUnavailable("the system random source is unavailable".to_string())
        })?;
        let capability = Capability {
            id: format!("cap-{}", crypto::encode_hex(&id_bytes)),
            principal,
            allowed_refs: normalized,
            expires_at: now.saturating_add(ttl_seconds),
            label: label.map(str::to_string),
        };
        let mut state = self.lock();
        state.retain(|_, entry| entry.expires_at > now);
        if state.len() >= MAX_CAPABILITIES {
            return Err(VaultError::StoreBusy(
                "too many active vault capabilities; retry after runs finish".to_string(),
            ));
        }
        state.insert(capability.id.clone(), capability.clone());
        Ok(capability)
    }

    pub fn authorize(
        &self,
        capability_id: &str,
        principal: &Principal,
        reference: &str,
        now: u64,
    ) -> bool {
        let canonical = match SecretRef::parse(reference) {
            Ok(reference) => reference.canonical(),
            Err(_) => return false,
        };
        let mut state = self.lock();
        let Some(capability) = state.get(capability_id) else {
            return false;
        };
        if capability.expires_at <= now {
            state.remove(capability_id);
            return false;
        }
        capability.principal == *principal && capability.allowed_refs.contains(&canonical)
    }

    pub fn revoke(&self, capability_id: &str) -> bool {
        self.lock().remove(capability_id).is_some()
    }

    pub fn revoke_run(&self, run_id: &str) -> usize {
        let mut state = self.lock();
        let before = state.len();
        state.retain(|_, capability| match &capability.principal {
            Principal::Agent { run_id: bound, .. } => bound != run_id,
            _ => true,
        });
        before - state.len()
    }

    pub fn revoke_bot(&self, bot_id: &str) -> usize {
        let mut state = self.lock();
        let before = state.len();
        state.retain(|_, capability| match &capability.principal {
            Principal::Bot(id) => id != bot_id,
            Principal::Agent { bot_id: id, .. } => id != bot_id,
            _ => true,
        });
        before - state.len()
    }

    pub fn revoke_all(&self) -> usize {
        let mut state = self.lock();
        let count = state.len();
        state.clear();
        count
    }

    pub fn list(&self, now: u64) -> Vec<Capability> {
        let mut state = self.lock();
        state.retain(|_, entry| entry.expires_at > now);
        let mut items: Vec<Capability> = state.values().cloned().collect();
        items.sort_by(|left, right| left.id.cmp(&right.id));
        items
    }

    pub fn count(&self) -> usize {
        self.lock().len()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Capability>> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
