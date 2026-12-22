//! The daemon-side relay subscription store (`<app-data>/push/relay_subscriptions.json`).
//!
//! Only a phone paired through S3.2 can create a record. The record holds the
//! minted endpoint, the device P-256 public key, the per-subscription auth
//! secret and last-seen time. It is written 0600, fails closed on corruption,
//! expires after 30 days unseen and is pruned on a forwarder 404/410 answer.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::json::Json;
use crate::time::{now_rfc3339, unix_millis};

use super::hex;
use super::relay_store_file::{load, persist, prune_expired, validate_subscription};

const SECRET_BYTES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelaySubscription {
    pub id: String,
    pub device_id: String,
    pub provider: String,
    pub app: String,
    pub environment: String,
    pub endpoint: String,
    pub device_public_key: String,
    pub auth_secret: String,
    pub created_at: String,
    pub last_seen: String,
    pub verified_at: Option<String>,
}

impl RelaySubscription {
    pub fn verified(&self) -> bool {
        self.verified_at.is_some()
    }

    pub fn secret_bytes(&self) -> Result<[u8; SECRET_BYTES], String> {
        let bytes = hex::decode(&self.auth_secret)?;
        bytes
            .try_into()
            .map_err(|_| "the relay auth secret has the wrong length".to_string())
    }

    pub fn public_key_bytes(&self) -> Result<Vec<u8>, String> {
        hex::decode(&self.device_public_key)
    }

    /// Redacted view for the channel route; the auth secret never leaves here.
    pub fn to_json(&self) -> Json {
        let mut entries = vec![
            ("subscription_id".to_string(), Json::string(&self.id)),
            ("device_id".to_string(), Json::string(&self.device_id)),
            ("provider".to_string(), Json::string(&self.provider)),
            ("app".to_string(), Json::string(&self.app)),
            ("environment".to_string(), Json::string(&self.environment)),
            ("endpoint".to_string(), Json::string(&self.endpoint)),
            ("created_at".to_string(), Json::string(&self.created_at)),
            ("last_seen".to_string(), Json::string(&self.last_seen)),
            ("verified".to_string(), Json::from(self.verified())),
        ];
        if let Some(verified_at) = &self.verified_at {
            entries.push(("verified_at".to_string(), Json::string(verified_at)));
        }
        Json::Object(entries)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayStoreError {
    Invalid(String),
    Unavailable(String),
}

impl fmt::Display for RelayStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) | Self::Unavailable(message) => formatter.write_str(message),
        }
    }
}

struct StoreState {
    subscriptions: Vec<RelaySubscription>,
    load_error: Option<String>,
}

pub struct RelaySubscriptionStore {
    path: PathBuf,
    state: Mutex<StoreState>,
}

impl RelaySubscriptionStore {
    pub fn open(app_data: &Path) -> Self {
        let path = app_data.join("push").join("relay_subscriptions.json");
        let (subscriptions, load_error) = match load(&path) {
            Ok(subscriptions) => (subscriptions, None),
            Err(message) => (Vec::new(), Some(message)),
        };
        Self {
            path,
            state: Mutex::new(StoreState {
                subscriptions,
                load_error,
            }),
        }
    }

    pub fn by_device(&self, device_id: &str) -> Result<Option<RelaySubscription>, RelayStoreError> {
        let mut state = self.lock()?;
        ensure_loaded(&state)?;
        let mut changed = false;
        prune_expired(&mut state.subscriptions, unix_millis(), &mut changed);
        if changed {
            persist(&self.path, &state.subscriptions).map_err(RelayStoreError::Unavailable)?;
        }
        Ok(state
            .subscriptions
            .iter()
            .find(|subscription| subscription.device_id == device_id)
            .cloned())
    }

    pub fn upsert(
        &self,
        subscription: RelaySubscription,
    ) -> Result<RelaySubscription, RelayStoreError> {
        validate_subscription(&subscription)?;
        let mut state = self.lock()?;
        ensure_loaded(&state)?;
        let mut changed = false;
        prune_expired(&mut state.subscriptions, unix_millis(), &mut changed);
        let mut subscriptions: Vec<RelaySubscription> = state
            .subscriptions
            .iter()
            .filter(|existing| existing.device_id != subscription.device_id)
            .cloned()
            .collect();
        subscriptions.push(subscription.clone());
        persist(&self.path, &subscriptions).map_err(RelayStoreError::Unavailable)?;
        state.subscriptions = subscriptions;
        Ok(subscription)
    }

    pub fn remove(&self, id: &str) -> Result<bool, RelayStoreError> {
        let mut state = self.lock()?;
        ensure_loaded(&state)?;
        let subscriptions: Vec<RelaySubscription> = state
            .subscriptions
            .iter()
            .filter(|subscription| subscription.id != id)
            .cloned()
            .collect();
        if subscriptions.len() == state.subscriptions.len() {
            return Ok(false);
        }
        persist(&self.path, &subscriptions).map_err(RelayStoreError::Unavailable)?;
        state.subscriptions = subscriptions;
        Ok(true)
    }

    pub fn clear(&self) -> Result<usize, RelayStoreError> {
        let mut state = self.lock()?;
        ensure_loaded(&state)?;
        let removed = state.subscriptions.len();
        if removed == 0 {
            return Ok(0);
        }
        persist(&self.path, &[]).map_err(RelayStoreError::Unavailable)?;
        state.subscriptions = Vec::new();
        Ok(removed)
    }

    pub fn touch(&self, id: &str) -> Result<Option<RelaySubscription>, RelayStoreError> {
        self.update(id, |subscription| {
            subscription.last_seen = now_rfc3339();
        })
    }

    pub fn verify(&self, id: &str) -> Result<Option<RelaySubscription>, RelayStoreError> {
        self.update(id, |subscription| {
            let now = now_rfc3339();
            subscription.last_seen = now.clone();
            subscription.verified_at = Some(now);
        })
    }

    fn update(
        &self,
        id: &str,
        change: impl FnOnce(&mut RelaySubscription),
    ) -> Result<Option<RelaySubscription>, RelayStoreError> {
        let mut state = self.lock()?;
        ensure_loaded(&state)?;
        let mut subscriptions = state.subscriptions.clone();
        let Some(found) = subscriptions
            .iter_mut()
            .find(|subscription| subscription.id == id)
        else {
            return Ok(None);
        };
        change(found);
        validate_subscription(found)?;
        let updated = found.clone();
        persist(&self.path, &subscriptions).map_err(RelayStoreError::Unavailable)?;
        state.subscriptions = subscriptions;
        Ok(Some(updated))
    }

    fn lock(&self) -> Result<MutexGuard<'_, StoreState>, RelayStoreError> {
        self.state.lock().map_err(|_| {
            RelayStoreError::Unavailable("the relay subscription store is unavailable".to_string())
        })
    }
}

fn ensure_loaded(state: &StoreState) -> Result<(), RelayStoreError> {
    match &state.load_error {
        Some(message) => Err(RelayStoreError::Unavailable(message.clone())),
        None => Ok(()),
    }
}
