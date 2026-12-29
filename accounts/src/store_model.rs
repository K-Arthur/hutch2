//! Serializable records in the accounts store. Card data never lives here; the
//! file is written atomically 0600 on Unix.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::auth::model::AuthStore;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StoreData {
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub processed_events: Vec<String>,
    #[serde(default)]
    pub founders_sold: u64,
    #[serde(default)]
    pub pending_founder_sessions: Vec<String>,
    #[serde(default)]
    pub sync_blobs: BTreeMap<String, SyncBlob>,
    #[serde(default)]
    pub auth: AuthStore,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub email: String,
    pub token_hash: String,
    pub referral_code: String,
    #[serde(default)]
    pub referred_by: Option<String>,
    #[serde(default)]
    pub trial_started_at: Option<u64>,
    #[serde(default)]
    pub trial_ends_at: Option<u64>,
    #[serde(default)]
    pub student_verified_at: Option<u64>,
    #[serde(default)]
    pub student_verified_until: Option<u64>,
    #[serde(default)]
    pub stripe_customer_id: Option<String>,
    #[serde(default)]
    pub stripe_subscription_id: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default)]
    pub current_period_end: Option<u64>,
    #[serde(default)]
    pub cancel_at_period_end: bool,
    #[serde(default)]
    pub refunded: bool,
    #[serde(default)]
    pub founder: bool,
    #[serde(default)]
    pub founder_guarantee_until: Option<u64>,
    #[serde(default)]
    pub supporter_amount_cents: Option<u64>,
    #[serde(default)]
    pub stopped_at: Option<u64>,
    #[serde(default)]
    pub stop_reason: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(default)]
    pub devices: Vec<Device>,
    #[serde(default)]
    pub referral_months: BTreeMap<String, u32>,
    #[serde(default)]
    pub password_hash: Option<String>,
    #[serde(default)]
    pub email_verified: bool,
    #[serde(default)]
    pub email_verified_at: Option<u64>,
    #[serde(default)]
    pub pending_email: Option<PendingEmail>,
}

/// An email address change awaiting confirmation through a link sent to the
/// new address. The old address stays active until the token is consumed.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingEmail {
    pub address: String,
    pub requested_at: u64,
}

fn default_status() -> String {
    "none".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Device {
    pub device_id: String,
    pub kind: String,
    pub name: String,
    pub registered_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncBlob {
    pub ciphertext: String,
    pub updated_at: u64,
}
