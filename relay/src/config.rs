//! Relay configuration: listen address, seal keys and provider credentials.
//!
//! Only configuration and keys survive a restart. No subscription store, no
//! database and no files are created by the running service.

use std::path::Path;

use serde::Deserialize;

use crate::seal::Sealer;

const DEFAULT_RATE_LIMIT: u32 = 60;
const DEFAULT_TTL_SECONDS: u64 = 3600;

#[derive(Clone, Deserialize)]
pub struct Config {
    pub listen: String,
    pub public_base_url: String,
    #[serde(default)]
    pub registration_token: Option<String>,
    pub seal_keys: Vec<SealKeyConfig>,
    pub active_seal_key: String,
    #[serde(default)]
    pub fcm: Option<FcmConfig>,
    #[serde(default)]
    pub apns: Option<ApnsConfig>,
    #[serde(default = "default_rate_limit")]
    pub rate_limit_per_minute: u32,
}

#[derive(Clone, Deserialize)]
pub struct SealKeyConfig {
    pub id: String,
    pub key: String,
}

#[derive(Clone, Deserialize)]
pub struct FcmConfig {
    pub project_id: String,
    pub app: String,
    pub environment: String,
    pub service_account: Option<String>,
    pub service_account_ref: Option<String>,
    #[serde(default)]
    pub token_uri: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct ApnsConfig {
    pub app: String,
    pub environment: String,
    pub team_id: String,
    pub key_id: String,
    pub private_key: Option<String>,
    pub private_key_ref: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
}

fn default_rate_limit() -> u32 {
    DEFAULT_RATE_LIMIT
}

/// Validated runtime configuration. Secrets stay inside and are never logged.
#[derive(Clone)]
pub struct RuntimeConfig {
    pub listen: String,
    pub public_base_url: String,
    pub registration_token: Option<String>,
    pub sealer: Sealer,
    pub fcm: Option<ResolvedFcm>,
    pub apns: Option<ResolvedApns>,
    pub rate_limit_per_minute: u32,
}

#[derive(Clone)]
pub struct ResolvedFcm {
    pub project_id: String,
    pub app: String,
    pub environment: String,
    pub service_account: String,
    pub token_uri: String,
    pub base_url: String,
}

#[derive(Clone)]
pub struct ResolvedApns {
    pub app: String,
    pub environment: String,
    pub team_id: String,
    pub key_id: String,
    pub private_key: String,
    pub base_url: String,
}

impl Config {
    /// Parse a JSON config file and resolve any `env:` or `file:` secret refs.
    pub fn load(path: &Path) -> Result<RuntimeConfig, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read the relay config: {error}"))?;
        let config: Config = serde_json::from_str(&text)
            .map_err(|error| format!("the relay config is malformed: {error}"))?;
        config.resolve()
    }
}

/// Default TTL used when a push request omits the header.
pub const fn default_ttl_seconds() -> u64 {
    DEFAULT_TTL_SECONDS
}
