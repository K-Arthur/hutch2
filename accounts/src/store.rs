//! Durable accounts, subscription identifiers, devices and opaque sync blobs.
//!
//! Only Stripe identifiers and entitlement state are stored; card data never
//! reaches this service. The file is written atomically 0600 on Unix.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::plans;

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

#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
    inner: Arc<Mutex<StoreData>>,
}

impl Store {
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let data = if path.exists() {
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("cannot read the accounts store: {error}"))?;
            serde_json::from_str(&text)
                .map_err(|error| format!("the accounts store is malformed: {error}"))?
        } else {
            StoreData::default()
        };
        Ok(Self {
            path,
            inner: Arc::new(Mutex::new(data)),
        })
    }

    pub fn with<T>(
        &self,
        change: impl FnOnce(&mut StoreData) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let mut data = self.lock()?;
        let result = change(&mut data)?;
        self.persist(&data)?;
        Ok(result)
    }

    pub fn read<T>(&self, view: impl FnOnce(&StoreData) -> T) -> Result<T, ApiError> {
        let data = self.lock()?;
        Ok(view(&data))
    }

    fn lock(&self) -> Result<MutexGuard<'_, StoreData>, ApiError> {
        self.inner
            .lock()
            .map_err(|_| ApiError::internal("the accounts store is unavailable"))
    }

    fn persist(&self, data: &StoreData) -> Result<(), ApiError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                ApiError::internal(&format!("cannot create the accounts directory: {error}"))
            })?;
        }
        let text = serde_json::to_string_pretty(data).map_err(|error| {
            ApiError::internal(&format!("cannot encode the accounts store: {error}"))
        })?;
        let temporary = self
            .path
            .with_extension(format!("tmp-{}", std::process::id()));
        write_private(&temporary, &text)?;
        std::fs::rename(&temporary, &self.path).map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            ApiError::internal(&format!("cannot replace the accounts store: {error}"))
        })
    }
}

#[derive(Clone, Debug)]
pub struct ApiError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, "invalid_request", message)
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(401, "unauthorized", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(404, "not_found", message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(409, code, message)
    }

    pub fn internal(message: &str) -> Self {
        Self::new(500, "internal_error", message)
    }

    pub fn to_json(&self) -> String {
        serde_json::json!({"error": {"code": self.code, "message": self.message}}).to_string()
    }
}

fn write_private(path: &PathBuf, text: &str) -> Result<(), ApiError> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|error| {
        ApiError::internal(&format!("cannot write the accounts store: {error}"))
    })?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| ApiError::internal(&format!("cannot write the accounts store: {error}")))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn random_token(prefix: &str, bytes: usize) -> Result<String, ApiError> {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer)
        .map_err(|_| ApiError::internal("the system random source is unavailable"))?;
    Ok(format!("{prefix}_{}", URL_SAFE_NO_PAD.encode(buffer)))
}

pub fn new_account(email: &str, now: u64) -> Result<(Account, String), ApiError> {
    let email = email.trim();
    if email.is_empty() || email.len() > 320 || !email.contains('@') {
        return Err(ApiError::bad_request("a valid email address is required"));
    }
    let id = random_token("acct", 12)?;
    let token = random_token("hat", 32)?;
    let referral_code = random_token("ref", 8)?;
    let account = Account {
        id: id.clone(),
        email: email.to_string(),
        token_hash: sha256_hex(token.as_bytes()),
        referral_code,
        referred_by: None,
        trial_started_at: None,
        trial_ends_at: None,
        student_verified_at: None,
        student_verified_until: None,
        stripe_customer_id: None,
        stripe_subscription_id: None,
        plan: None,
        status: "none".to_string(),
        current_period_end: None,
        cancel_at_period_end: false,
        refunded: false,
        founder: false,
        founder_guarantee_until: None,
        supporter_amount_cents: None,
        stopped_at: None,
        stop_reason: None,
        created_at: now,
        updated_at: now,
        devices: Vec::new(),
        referral_months: BTreeMap::new(),
    };
    Ok((account, token))
}

pub fn authenticate<'a>(data: &'a StoreData, token: &str) -> Option<&'a Account> {
    let hash = sha256_hex(token.as_bytes());
    data.accounts
        .iter()
        .find(|account| account.token_hash == hash)
}

pub fn authenticate_by_id<'a>(
    data: &'a StoreData,
    account_id: &str,
    token: &str,
) -> Option<&'a Account> {
    let account = authenticate(data, token)?;
    (account.id == account_id).then_some(account)
}

pub fn authenticate_by_id_mut<'a>(
    data: &'a mut StoreData,
    account_id: &str,
    token: &str,
) -> Option<&'a mut Account> {
    let hash = sha256_hex(token.as_bytes());
    data.accounts
        .iter_mut()
        .find(|account| account.id == account_id && account.token_hash == hash)
}

pub fn register_device(
    account: &mut Account,
    kind: &str,
    device_id: &str,
    name: &str,
    now: u64,
) -> Result<(), ApiError> {
    validate_device_fields(kind, device_id, name)?;
    if let Some(existing) = account
        .devices
        .iter_mut()
        .find(|device| device.device_id == device_id)
    {
        if existing.kind != kind {
            return Err(ApiError::conflict(
                "device_kind_mismatch",
                "This device is already registered as a different kind of device.",
            ));
        }
        existing.name = name.trim().to_string();
        existing.registered_at = now;
        return Ok(());
    }
    check_household_limit(account, kind)?;
    account.devices.push(Device {
        device_id: device_id.to_string(),
        kind: kind.to_string(),
        name: name.trim().to_string(),
        registered_at: now,
    });
    Ok(())
}

fn validate_device_fields(kind: &str, device_id: &str, name: &str) -> Result<(), ApiError> {
    if !matches!(kind, "desktop" | "phone") {
        return Err(ApiError::bad_request(
            "device kind must be desktop or phone",
        ));
    }
    if device_id.is_empty() || device_id.len() > 128 || device_id.chars().any(char::is_control) {
        return Err(ApiError::bad_request("the device id is malformed"));
    }
    let name = name.trim();
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(ApiError::bad_request("the device name is malformed"));
    }
    Ok(())
}

fn check_household_limit(account: &Account, kind: &str) -> Result<(), ApiError> {
    let (used, limit, label) = if kind == "desktop" {
        (
            account
                .devices
                .iter()
                .filter(|d| d.kind == "desktop")
                .count(),
            plans::MAX_DESKTOPS,
            "computers",
        )
    } else {
        (
            account.devices.iter().filter(|d| d.kind == "phone").count(),
            plans::MAX_PHONES,
            "phones",
        )
    };
    if used >= limit {
        return Err(ApiError::conflict(
            "household_limit_reached",
            format!(
                "This household already has {limit} {label}. Remove one before adding another; the limit is {limit} {label} on one subscription."
            ),
        ));
    }
    Ok(())
}

pub fn remove_device(account: &mut Account, device_id: &str) -> bool {
    let before = account.devices.len();
    account
        .devices
        .retain(|device| device.device_id != device_id);
    account.devices.len() != before
}

pub fn year_key(now: u64) -> String {
    // 1970-01-01 plus whole years is approximated through 365-day years for the
    // referral ledger key; the cap is an annual allowance, not a calendar date.
    let year = 1970 + now / 31_536_000;
    year.to_string()
}

pub fn award_referral_month(account: &mut Account, now: u64) -> bool {
    let key = year_key(now);
    let count = account.referral_months.entry(key).or_insert(0);
    if *count >= plans::REFERRAL_MAX_MONTHS_PER_YEAR {
        return false;
    }
    *count += 1;
    true
}
