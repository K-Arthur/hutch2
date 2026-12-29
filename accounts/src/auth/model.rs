//! Persisted authentication state in the accounts store. Session, refresh,
//! reset and verification tokens are stored only as SHA-256 hashes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AuthStore {
    #[serde(default)]
    pub sessions: Vec<SessionRecord>,
    #[serde(default)]
    pub login_attempts: BTreeMap<String, LoginAttempt>,
    #[serde(default)]
    pub tokens: Vec<OneTimeToken>,
    #[serde(default)]
    pub audit: Vec<AuthAudit>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub account_id: String,
    pub access_hash: String,
    pub refresh_hash: String,
    #[serde(default)]
    pub previous_refresh_hash: Option<String>,
    pub csrf_token: String,
    pub created_at: u64,
    pub last_seen_at: u64,
    pub access_expires_at: u64,
    pub refresh_expires_at: u64,
    pub absolute_expires_at: u64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub reauthenticated_at: Option<u64>,
}

impl SessionRecord {
    /// Public session view. Never includes token hashes or the CSRF value.
    pub fn view(&self, now: u64, current_id: Option<&str>) -> Value {
        json!({
            "id": self.id,
            "current": current_id == Some(self.id.as_str()),
            "label": self.label,
            "created_at": self.created_at,
            "last_seen_at": self.last_seen_at,
            "access_expires_at": self.access_expires_at,
            "refresh_expires_at": self.refresh_expires_at,
            "absolute_expires_at": self.absolute_expires_at,
            "expired": self.absolute_expires_at <= now,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginAttempt {
    pub failures: u32,
    pub first_failure_at: u64,
    pub last_failure_at: u64,
    pub locked_until: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OneTimeToken {
    pub id: String,
    pub kind: String,
    pub token_hash: String,
    pub account_id: String,
    pub email: String,
    pub created_at: u64,
    pub expires_at: u64,
    #[serde(default)]
    pub used_at: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthAudit {
    pub ts: u64,
    pub event: String,
    #[serde(default)]
    pub account_id: Option<String>,
    pub outcome: String,
    #[serde(default)]
    pub detail: Option<String>,
}
