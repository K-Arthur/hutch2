//! File and OS-keychain key sources for the Vault master key. The key file is
//! refused inside app-data and must be owner-only; the keychain is accessed
//! through `secret-tool` without a shell.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::json::Json;

use super::error::VaultError;
use super::key::{
    KEY_RING_VERSION, KEYCHAIN_PROVIDER, KEYCHAIN_SERVICE, KeyRing, MasterKey, key_unavailable,
};

const MAX_KEY_FILE_BYTES: u64 = 64 * 1024;

pub(super) fn load_key_file(app_data: &Path, path: &Path) -> Result<KeyRing, VaultError> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        VaultError::KeyUnavailable(format!("the vault key file cannot be read: {error}"))
    })?;
    if !metadata.is_file() {
        return Err(VaultError::KeyUnavailable(
            "the vault key path is not a file".to_string(),
        ));
    }
    if metadata.len() > MAX_KEY_FILE_BYTES {
        return Err(VaultError::KeyUnavailable(
            "the vault key file is too large".to_string(),
        ));
    }
    reject_key_inside_app_data(app_data, path)?;
    reject_broad_permissions(path, &metadata)?;
    let text = std::fs::read_to_string(path).map_err(|error| {
        VaultError::KeyUnavailable(format!("the vault key file cannot be read: {error}"))
    })?;
    let trimmed = text.trim();
    let ring = if trimmed.as_bytes().first() == Some(&0x7b) {
        KeyRing::from_key_ring_json(trimmed)?
    } else {
        KeyRing::from_master_hex(trimmed)?
    };
    if !ring.keys.contains_key(&ring.active_id) {
        return Err(VaultError::KeyUnavailable(
            "the vault key ring has no active key".to_string(),
        ));
    }
    Ok(KeyRing {
        source: "key_file".to_string(),
        ..ring
    })
}

pub fn key_ring_json(active_hex: &str) -> Result<String, VaultError> {
    let active = MasterKey::from_hex(active_hex)?;
    let value = Json::object(vec![
        ("version", Json::string(KEY_RING_VERSION)),
        ("active", Json::string(active.id())),
        (
            "keys",
            Json::Object(vec![(
                active.id().to_string(),
                Json::string(active_hex.trim()),
            )]),
        ),
    ]);
    Ok(value.to_string())
}

pub fn write_key_file(path: &Path, active_hex: &str) -> Result<(), VaultError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            VaultError::Io(format!("cannot create the vault key folder: {error}"))
        })?;
    }
    let text = key_ring_json(active_hex)?;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| VaultError::Io(format!("cannot write the vault key file: {error}")))?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.write_all(b"\n"))
        .and_then(|_| file.sync_all())
        .map_err(|error| VaultError::Io(format!("cannot write the vault key file: {error}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn lookup_keychain() -> Result<Option<String>, VaultError> {
    let output = Command::new("secret-tool")
        .args([
            "lookup",
            "service",
            KEYCHAIN_SERVICE,
            "provider",
            KEYCHAIN_PROVIDER,
        ])
        .stdin(Stdio::null())
        .output();
    let output = match output {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(key_unavailable());
        }
        Err(error) => {
            return Err(VaultError::KeyUnavailable(format!(
                "the OS keychain lookup for the vault master key failed: {error}"
            )));
        }
    };
    if !output.status.success() {
        return Ok(None);
    }
    let value = String::from_utf8(output.stdout).map_err(|_| {
        VaultError::KeyUnavailable(
            "the vault key in the OS keychain is not valid UTF-8".to_string(),
        )
    })?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ok(Some(trimmed.to_string()))
}

pub fn store_keychain(key_hex: &str) -> Result<(), VaultError> {
    let mut child = Command::new("secret-tool")
        .args([
            "store",
            "--label",
            "Hutch Vault master key",
            "service",
            KEYCHAIN_SERVICE,
            "provider",
            KEYCHAIN_PROVIDER,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            VaultError::KeyUnavailable(format!(
                "the OS keychain is unavailable to store the vault master key: {error}"
            ))
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(key_hex.trim().as_bytes())
            .and_then(|_| stdin.write_all(b"\n"))
            .map_err(|error| {
                VaultError::KeyUnavailable(format!("cannot store the vault key: {error}"))
            })?;
    }
    let status = child.wait().map_err(|error| {
        VaultError::KeyUnavailable(format!("cannot finish storing the vault key: {error}"))
    })?;
    if !status.success() {
        return Err(VaultError::KeyUnavailable(
            "the vault master key could not be stored in the OS keychain".to_string(),
        ));
    }
    Ok(())
}

fn reject_key_inside_app_data(app_data: &Path, path: &Path) -> Result<(), VaultError> {
    let canonical_key = path.canonicalize().map_err(|error| {
        VaultError::KeyUnavailable(format!("cannot resolve the vault key file: {error}"))
    })?;
    if let Ok(canonical_data) = app_data.canonicalize()
        && canonical_key.starts_with(&canonical_data)
    {
        return Err(VaultError::KeyUnavailable(
            "the vault key file must not live inside the app-data directory: keep the only copy \
             of the master key away from the encrypted store"
                .to_string(),
        ));
    }
    let absolute_data = absolute_path(app_data);
    let absolute_key = absolute_path(&canonical_key);
    if absolute_key.starts_with(&absolute_data) {
        return Err(VaultError::KeyUnavailable(
            "the vault key file must not live inside the app-data directory".to_string(),
        ));
    }
    Ok(())
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

fn reject_broad_permissions(path: &Path, metadata: &std::fs::Metadata) -> Result<(), VaultError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(VaultError::KeyUnavailable(format!(
                "the vault key file {} must not be readable or writable by group or others (use 0600)",
                path.display()
            )));
        }
    }
    let _ = (path, metadata);
    Ok(())
}
