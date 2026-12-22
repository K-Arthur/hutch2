//! Shared validation and error types for the daemon relay subscription path.

use std::fmt;

use crate::time::{duration_until, now_rfc3339};

use super::hex;
use super::relay_store::RelaySubscription;

const SUBSCRIPTION_BYTES: usize = 16;
const PUBLIC_KEY_BYTES: usize = 65;
const SECRET_BYTES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayRegisterError {
    DeviceNotFound(String),
    DeviceNotPaired(String),
    InvalidPublicKey(String),
    InvalidSecret(String),
    RelayNotConfigured,
    RelayUnavailable(String),
    StoreUnavailable(String),
    EntropyUnavailable,
    Account {
        code: &'static str,
        status: u16,
        message: String,
    },
}

impl fmt::Display for RelayRegisterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceNotFound(message)
            | Self::DeviceNotPaired(message)
            | Self::InvalidPublicKey(message)
            | Self::InvalidSecret(message)
            | Self::RelayUnavailable(message)
            | Self::StoreUnavailable(message) => formatter.write_str(message),
            Self::RelayNotConfigured => formatter.write_str("the relay is not configured"),
            Self::EntropyUnavailable => {
                formatter.write_str("the system random source is unavailable")
            }
            Self::Account { message, .. } => formatter.write_str(message),
        }
    }
}

impl RelayRegisterError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::DeviceNotFound(_) => "device_not_found",
            Self::DeviceNotPaired(_) => "device_not_paired",
            Self::InvalidPublicKey(_) => "invalid_relay_public_key",
            Self::InvalidSecret(_) => "invalid_relay_secret",
            Self::RelayNotConfigured => "relay_not_configured",
            Self::RelayUnavailable(_) => "relay_unavailable",
            Self::StoreUnavailable(_) => "relay_store_unavailable",
            Self::EntropyUnavailable => "relay_entropy_unavailable",
            Self::Account { code, .. } => code,
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Self::DeviceNotFound(_) => 404,
            Self::DeviceNotPaired(_) => 403,
            Self::InvalidPublicKey(_) | Self::InvalidSecret(_) => 400,
            Self::RelayNotConfigured | Self::RelayUnavailable(_) | Self::StoreUnavailable(_) => 503,
            Self::EntropyUnavailable => 503,
            Self::Account { status, .. } => *status,
        }
    }
}

pub fn normalize_public_key(value: &str) -> Result<String, RelayRegisterError> {
    if !hex::is_hex_bytes(value, PUBLIC_KEY_BYTES) {
        return Err(RelayRegisterError::InvalidPublicKey(
            "the relay public key must be 130 hex characters".to_string(),
        ));
    }
    let normalized = hex::normalize(value).map_err(RelayRegisterError::InvalidPublicKey)?;
    let bytes = hex::decode(&normalized).map_err(RelayRegisterError::InvalidPublicKey)?;
    if !hutch_push_crypto::validate_device_public_key(&bytes) {
        return Err(RelayRegisterError::InvalidPublicKey(
            "the relay public key is not an uncompressed P-256 point".to_string(),
        ));
    }
    Ok(normalized)
}

pub fn normalize_secret(value: &str) -> Result<String, RelayRegisterError> {
    if !hex::is_hex_bytes(value, SECRET_BYTES) {
        return Err(RelayRegisterError::InvalidSecret(
            "the relay auth secret must be 32 hex characters".to_string(),
        ));
    }
    hex::normalize(value).map_err(RelayRegisterError::InvalidSecret)
}

pub fn new_subscription_id() -> Result<String, RelayRegisterError> {
    let mut bytes = [0u8; SUBSCRIPTION_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| RelayRegisterError::EntropyUnavailable)?;
    Ok(format!("sub-{}", hex::encode(&bytes)))
}

pub struct SubscriptionDraft {
    pub id: String,
    pub device_id: String,
    pub provider: String,
    pub app: String,
    pub environment: String,
    pub endpoint: String,
    pub public_key: String,
    pub secret: String,
}

pub fn build_subscription(draft: SubscriptionDraft) -> RelaySubscription {
    let now = now_rfc3339();
    RelaySubscription {
        id: draft.id,
        device_id: draft.device_id,
        provider: draft.provider,
        app: draft.app,
        environment: draft.environment,
        endpoint: draft.endpoint,
        device_public_key: draft.public_key,
        auth_secret: draft.secret,
        created_at: now.clone(),
        last_seen: now,
        verified_at: None,
    }
}

pub fn ttl_seconds(expires_at: &str) -> u64 {
    duration_until(expires_at)
        .map(|duration| duration.as_secs())
        .unwrap_or(3_600)
        .clamp(60, 86_400)
}
