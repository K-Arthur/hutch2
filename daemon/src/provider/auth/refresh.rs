//! Refresh serialization and expiry helpers for account-scoped credentials.
//!
//! Rotating refresh tokens must never be refreshed concurrently: a second
//! exchange can be treated as token reuse and revoke the account. Callers take
//! a per-account lock, then re-read the stored token state inside the lock.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const DEFAULT_REFRESH_MARGIN_SECONDS: u64 = 300;

#[derive(Default)]
pub struct RefreshGate {
    gates: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
}

impl RefreshGate {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_for(&self, key: &str) -> Result<Arc<Mutex<()>>, String> {
        let mut gates = self
            .gates
            .lock()
            .map_err(|_| "refresh gate map lock poisoned".to_string())?;
        Ok(Arc::clone(
            gates
                .entry(key.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        ))
    }

    /// Run one action under the refresh lock for `key`. Concurrent callers for
    /// the same key serialize; callers for other accounts do not block.
    pub fn with_lock<T>(&self, key: &str, action: impl FnOnce() -> T) -> Result<T, String> {
        let gate = self.lock_for(key)?;
        let _guard = gate
            .lock()
            .map_err(|_| format!("refresh lock for {key} poisoned"))?;
        Ok(action())
    }
}

/// Whether a credential with a known expiry is expired or inside the refresh
/// margin. A missing expiry stays unknown rather than treated as valid.
pub fn needs_refresh(expires_at: Option<u64>, now: u64, margin_seconds: u64) -> bool {
    expires_at.is_some_and(|expires| expires <= now.saturating_add(margin_seconds))
}

pub fn is_expired(expires_at: Option<u64>, now: u64) -> bool {
    expires_at.is_some_and(|expires| expires <= now)
}

pub fn refresh_margin_seconds() -> u64 {
    DEFAULT_REFRESH_MARGIN_SECONDS
}
