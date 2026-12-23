//! Permissioned file fallback for the credential seam, used when no OS
//! keychain is available or `HUTCH_CREDENTIAL_STORE=file` is set. The file is
//! `secrets/credentials.json` under app-data, mode 0600 in a 0700 folder on
//! Unix, and is never recorded in logs, transcripts or provider records.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::json::{self, Json};

const FILE_NAME: &str = "secrets/credentials.json";
const MAX_FILE_BYTES: u64 = 1024 * 1024;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn write_lock() -> MutexGuard<'static, ()> {
    WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn lookup(app_data: Option<&Path>, slot: &str) -> Result<Option<String>, String> {
    let Some(path) = path(app_data)? else {
        return Ok(None);
    };
    let entries = read_entries(&path)?;
    Ok(entries
        .into_iter()
        .find(|(key, _)| key == slot)
        .map(|(_, value)| value))
}

pub(super) fn present(app_data: Option<&Path>, slot: &str) -> Result<bool, String> {
    Ok(lookup(app_data, slot)?.is_some())
}

pub(super) fn store(app_data: Option<&Path>, slot: &str, secret: &str) -> Result<(), String> {
    if secret.is_empty() {
        return Err("refusing to store an empty credential".to_string());
    }
    let _guard = write_lock();
    let path = path(app_data)?.ok_or_else(|| {
        "cannot determine the Hutch app-data directory for the secret file".to_string()
    })?;
    let mut entries = read_entries(&path)?;
    match entries.iter_mut().find(|(key, _)| key == slot) {
        Some(entry) => entry.1 = secret.to_string(),
        None => entries.push((slot.to_string(), secret.to_string())),
    }
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    write_entries(&path, &entries)
}

pub(super) fn remove(app_data: Option<&Path>, slot: &str) -> Result<bool, String> {
    let _guard = write_lock();
    let Some(path) = path(app_data)? else {
        return Ok(false);
    };
    let mut entries = read_entries(&path)?;
    let before = entries.len();
    entries.retain(|(key, _)| key != slot);
    if entries.len() == before {
        return Ok(false);
    }
    if entries.is_empty() {
        remove_file(&path)?;
        return Ok(true);
    }
    write_entries(&path, &entries)?;
    Ok(true)
}

fn path(app_data: Option<&Path>) -> Result<Option<PathBuf>, String> {
    if let Some(root) = app_data {
        return Ok(Some(root.join(FILE_NAME)));
    }
    let Ok(root) = crate::supervisor::paths::app_data_dir() else {
        return Ok(None);
    };
    Ok(Some(root.join(FILE_NAME)))
}

fn read_entries(path: &Path) -> Result<Vec<(String, String)>, String> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot inspect the Hutch secret file: {error}")),
    };
    if metadata.len() > MAX_FILE_BYTES {
        return Err("the Hutch secret file is too large".to_string());
    }
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read the Hutch secret file: {error}"))?;
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let value =
        json::parse(&text).map_err(|_| "the Hutch secret file is not valid JSON".to_string())?;
    let entries = value
        .as_object()
        .ok_or_else(|| "the Hutch secret file must be a JSON object".to_string())?;
    let mut out = Vec::new();
    for (key, value) in entries {
        let secret = value
            .as_str()
            .ok_or_else(|| "the Hutch secret file contains a non-string secret".to_string())?;
        if !secret.is_empty() {
            out.push((key.clone(), secret.to_string()));
        }
    }
    out.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(out)
}

fn write_entries(path: &Path, entries: &[(String, String)]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        restrict(parent, 0o700)?;
    }
    let object = entries
        .iter()
        .map(|(key, value)| (key.clone(), Json::string(value)))
        .collect();
    let text = format!("{}\n", Json::Object(object));
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    write_private(&temp, &text)?;
    fs::rename(&temp, path)
        .map_err(|error| format!("cannot finish the Hutch secret file: {error}"))?;
    restrict(path, 0o600)
}

fn remove_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove the Hutch secret file: {error}")),
    }
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("cannot open the Hutch secret file: {error}"))?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("cannot write the Hutch secret file: {error}"))?;
    restrict(path, 0o600)
}

fn restrict(path: &Path, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|error| format!("cannot restrict {} permissions: {error}", path.display()))?;
    }
    let _ = (path, mode);
    Ok(())
}

#[cfg(test)]
#[path = "file_store_tests.rs"]
mod tests;
