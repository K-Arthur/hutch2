//! Durable accounts, subscription identifiers, devices, auth state and opaque
//! sync blobs.
//!
//! Every read and write reloads the file under both an in-process mutex and an
//! OS advisory lock on a sidecar lock file. Multiple accounts processes that
//! share one data file therefore see the same sessions, revocations, throttles
//! and one-time token consumptions without stale caches.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

pub use crate::error::ApiError;
pub use crate::store_model::{Account, Device, PendingEmail, StoreData, SyncBlob};

use crate::plans;

#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
    lock_path: PathBuf,
}

static PATH_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

impl Store {
    pub fn open(path: PathBuf) -> Result<Self, String> {
        if path.exists() {
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("cannot read the accounts store: {error}"))?;
            serde_json::from_str::<StoreData>(&text)
                .map_err(|error| format!("the accounts store is malformed: {error}"))?;
        }
        let lock_path = path.with_extension("lock");
        Ok(Self { path, lock_path })
    }

    /// Serialize a read-modify-write against every other thread and process
    /// sharing this data file. Mutations performed before an API error are
    /// committed too: throttles, audit denials, challenge attempts and
    /// consumed one-time tokens must survive the refused request. Callers
    /// validate inputs before mutating anything else.
    pub fn with<T>(
        &self,
        change: impl FnOnce(&mut StoreData) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let process = process_lock(&self.path);
        let _process_guard = process
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _file_lock = self.acquire_file_lock()?;
        let mut data = self.load()?;
        let result = change(&mut data);
        self.persist(&data)?;
        result
    }

    pub fn read<T>(&self, view: impl FnOnce(&StoreData) -> T) -> Result<T, ApiError> {
        let process = process_lock(&self.path);
        let _process_guard = process
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _file_lock = self.acquire_file_lock()?;
        let data = self.load()?;
        Ok(view(&data))
    }

    fn acquire_file_lock(&self) -> Result<std::fs::File, ApiError> {
        if let Some(parent) = self.lock_path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                ApiError::internal(&format!("cannot create the accounts directory: {error}"))
            })?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.create(true).read(true).write(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&self.lock_path).map_err(|error| {
            ApiError::internal(&format!("cannot open the accounts lock file: {error}"))
        })?;
        file.lock().map_err(|error| {
            ApiError::internal(&format!("cannot lock the accounts store: {error}"))
        })?;
        Ok(file)
    }

    fn load(&self) -> Result<StoreData, ApiError> {
        if !self.path.exists() {
            return Ok(StoreData::default());
        }
        let text = std::fs::read_to_string(&self.path).map_err(|error| {
            ApiError::internal(&format!("cannot read the accounts store: {error}"))
        })?;
        serde_json::from_str(&text).map_err(|error| {
            ApiError::internal(&format!("the accounts store is malformed: {error}"))
        })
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
        let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temporary = self
            .path
            .with_extension(format!("tmp-{}-{sequence}", std::process::id()));
        write_private(&temporary, &text)?;
        std::fs::rename(&temporary, &self.path).map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            ApiError::internal(&format!("cannot replace the accounts store: {error}"))
        })
    }
}

fn process_lock(path: &Path) -> Arc<Mutex<()>> {
    let registry = PATH_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Arc::clone(
        map.entry(path.to_path_buf())
            .or_insert_with(|| Arc::new(Mutex::new(()))),
    )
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
    new_account_with_password(email, None, now)
}

pub fn new_account_with_password(
    email: &str,
    password_hash: Option<String>,
    now: u64,
) -> Result<(Account, String), ApiError> {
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
        password_hash,
        email_verified: false,
        email_verified_at: None,
        pending_email: None,
    };
    Ok((account, token))
}

pub fn authenticate<'a>(data: &'a StoreData, token: &str) -> Option<&'a Account> {
    let hash = sha256_hex(token.as_bytes());
    data.accounts.iter().find(|account| {
        crate::auth::encoding::constant_time_eq(account.token_hash.as_bytes(), hash.as_bytes())
    })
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
    data.accounts.iter_mut().find(|account| {
        account.id == account_id
            && crate::auth::encoding::constant_time_eq(
                account.token_hash.as_bytes(),
                hash.as_bytes(),
            )
    })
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
                .filter(|device| device.kind == "desktop")
                .count(),
            plans::MAX_DESKTOPS,
            "computers",
        )
    } else {
        (
            account
                .devices
                .iter()
                .filter(|device| device.kind == "phone")
                .count(),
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
    // referral ledger key; the cap is an annual allowance, not a calendar day.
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
