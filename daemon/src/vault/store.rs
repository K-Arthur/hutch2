//! Encrypted Vault store persistence with atomic writes, private permissions
//! and a short cross-process lock for read-modify-write operations.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::json::{self, Json};

use super::error::VaultError;
use super::record::{STORE_VERSION, SecretRecord};

const MAX_STORE_BYTES: u64 = 16 * 1024 * 1024;
const LOCK_WAIT: Duration = Duration::from_millis(750);
const LOCK_RETRY: Duration = Duration::from_millis(10);
const STALE_LOCK: Duration = Duration::from_secs(30);

pub fn store_path(app_data: &Path) -> PathBuf {
    app_data.join("vault").join("store.json")
}

pub fn audit_path(app_data: &Path) -> PathBuf {
    app_data.join("vault").join("audit.jsonl")
}

pub fn ensure_vault_dir(app_data: &Path) -> Result<PathBuf, VaultError> {
    let dir = app_data.join("vault");
    fs::create_dir_all(&dir)
        .map_err(|error| VaultError::Io(format!("cannot create the vault directory: {error}")))?;
    restrict_dir(&dir)?;
    Ok(dir)
}

pub fn load(path: &Path) -> Result<Vec<SecretRecord>, VaultError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(VaultError::Io(format!(
                "cannot inspect the vault store: {error}"
            )));
        }
    };
    if metadata.len() > MAX_STORE_BYTES {
        return Err(VaultError::Invalid(
            "the vault store is too large".to_string(),
        ));
    }
    let text = fs::read_to_string(path)
        .map_err(|error| VaultError::Io(format!("cannot read the vault store: {error}")))?;
    if text.trim().is_empty() {
        return Err(VaultError::Invalid("the vault store is empty".to_string()));
    }
    let value = json::parse(&text)
        .map_err(|_| VaultError::Invalid("the vault store is not valid JSON".to_string()))?;
    let version = value.get("version").and_then(Json::as_str).unwrap_or("");
    if version != STORE_VERSION {
        return Err(VaultError::Unsupported(format!(
            "vault store version {version} is not supported"
        )));
    }
    let records = value
        .get("records")
        .and_then(Json::as_array)
        .ok_or_else(|| VaultError::Invalid("the vault store has no records list".to_string()))?;
    records.iter().map(SecretRecord::from_json).collect()
}

pub fn save(path: &Path, records: &[SecretRecord]) -> Result<(), VaultError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            VaultError::Io(format!("cannot create the vault directory: {error}"))
        })?;
        restrict_dir(parent)?;
    }
    let stored = records.iter().map(SecretRecord::to_json).collect();
    let value = Json::object(vec![
        ("version", Json::string(STORE_VERSION)),
        ("records", Json::Array(stored)),
    ]);
    write_atomic(path, &format!("{value}\n"))
}

pub fn write_atomic(path: &Path, text: &str) -> Result<(), VaultError> {
    let temporary = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    write_private(&temporary, text)?;
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        VaultError::Io(format!("cannot replace the vault file: {error}"))
    })?;
    restrict_file(path)
}

pub fn write_private(path: &Path, text: &str) -> Result<(), VaultError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| VaultError::Io(format!("cannot create the vault file: {error}")))?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| VaultError::Io(format!("cannot write the vault file: {error}")))?;
    restrict_file(path)
}

pub fn restrict_dir(path: &Path) -> Result<(), VaultError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|error| {
            VaultError::Io(format!("cannot restrict the vault folder: {error}"))
        })?;
    }
    let _ = path;
    Ok(())
}

pub fn restrict_file(path: &Path) -> Result<(), VaultError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| VaultError::Io(format!("cannot restrict the vault file: {error}")))?;
    }
    let _ = path;
    Ok(())
}

/// A best-effort exclusive lock for a Vault read-modify-write operation. The
/// daemon serializes in-process with its own mutex; this protects a short
/// window when a CLI and the daemon are both open.
pub struct StoreLock {
    path: PathBuf,
}

impl StoreLock {
    pub fn acquire(app_data: &Path) -> Result<Self, VaultError> {
        let dir = ensure_vault_dir(app_data)?;
        let path = dir.join("lock");
        let deadline = Instant::now() + LOCK_WAIT;
        loop {
            match create_lock(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    if stale_lock(&path)? {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    if Instant::now() >= deadline {
                        return Err(VaultError::StoreBusy(
                            "the vault is busy with another update; try again".to_string(),
                        ));
                    }
                    std::thread::sleep(LOCK_RETRY);
                }
                Err(error) => {
                    return Err(VaultError::Io(format!(
                        "cannot create the vault lock: {error}"
                    )));
                }
            }
        }
    }
}

impl Drop for StoreLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn create_lock(path: &Path) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    writeln!(file, "{}", std::process::id())?;
    file.sync_all()
}

fn stale_lock(path: &Path) -> Result<bool, VaultError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(true),
        Err(error) => {
            return Err(VaultError::Io(format!(
                "cannot inspect the vault lock: {error}"
            )));
        }
    };
    let age = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .unwrap_or_default();
    if age > STALE_LOCK {
        return Ok(true);
    }
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(false);
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return Ok(false);
    };
    #[cfg(unix)]
    {
        if !Path::new(&format!("/proc/{pid}")).exists() && age > Duration::from_secs(1) {
            return Ok(true);
        }
    }
    let _ = pid;
    Ok(false)
}
