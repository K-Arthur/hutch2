//! Persisted authentication state in the accounts store. Passwords are Argon2id
//! PHC strings; session, refresh, reset, verification, MFA secret and recovery
//! code material is either hashed or stored only in the 0600 accounts file.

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
    #[serde(default)]
    pub mfa: BTreeMap<String, MfaRecord>,
    #[serde(default)]
    pub mfa_challenges: Vec<MfaChallenge>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub account_id: String,
    pub access_hash: String,
    pub refresh_hash: String,
    #[serde(default)]
    pub previous_refresh_hash: Option<String>,
    #[serde(default)]
    pub previous_refresh_grace_until: u64,
    #[serde(default)]
    pub previous_access_hash: Option<String>,
    #[serde(default)]
    pub previous_access_expires_at: u64,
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

#[derive(Clone, Debug, Serialize)]
pub struct SessionSummary {
    pub id: String,
    pub current: bool,
    pub label: String,
    pub created_at: u64,
    pub last_seen_at: u64,
    pub access_expires_at: u64,
    pub refresh_expires_at: u64,
    pub absolute_expires_at: u64,
}

impl SessionRecord {
    /// Public session view. Never includes token hashes or the CSRF value.
    pub fn summary(&self, current_id: Option<&str>) -> SessionSummary {
        SessionSummary {
            id: self.id.clone(),
            current: current_id == Some(self.id.as_str()),
            label: self.label.clone(),
            created_at: self.created_at,
            last_seen_at: self.last_seen_at,
            access_expires_at: self.access_expires_at,
            refresh_expires_at: self.refresh_expires_at,
            absolute_expires_at: self.absolute_expires_at,
        }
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
    #[serde(default)]
    pub pending_email: Option<String>,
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

impl AuthAudit {
    pub fn view(&self) -> Value {
        json!({
            "ts": self.ts,
            "event": self.event,
            "account_id": self.account_id,
            "outcome": self.outcome,
            "detail": self.detail,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MfaRecord {
    pub secret: String,
    #[serde(default)]
    pub confirmed: bool,
    pub created_at: u64,
    #[serde(default)]
    pub confirmed_at: Option<u64>,
    #[serde(default)]
    pub last_used_step: Option<u64>,
    #[serde(default)]
    pub recovery_codes: Vec<RecoveryCode>,
    #[serde(default)]
    pub recovery_generated_at: Option<u64>,
}

impl MfaRecord {
    pub fn view(&self) -> Value {
        json!({
            "enabled": self.confirmed,
            "recovery_codes_remaining": self
                .recovery_codes
                .iter()
                .filter(|code| code.used_at.is_none())
                .count(),
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecoveryCode {
    pub hash: String,
    #[serde(default)]
    pub used_at: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MfaChallenge {
    pub id: String,
    pub account_id: String,
    pub token_hash: String,
    pub created_at: u64,
    pub expires_at: u64,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub label: String,
}
