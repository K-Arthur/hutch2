//! Permissioned file fallback for desktop credential checks and storage.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde_json::{Map, Value};

const FILE_NAME: &str = "secrets/credentials.json";
const MAX_FILE_BYTES: u64 = 1024 * 1024;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn write_lock() -> MutexGuard<'static, ()> {
    WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn exists(root: &Path, slot: &str) -> Result<bool, String> {
    Ok(read(root)?.contains_key(slot))
}

pub(super) fn store(root: &Path, slot: &str, secret: &str) -> Result<(), String> {
    if secret.is_empty() {
        return Err("The credential must not be empty.".to_string());
    }
    let _guard = write_lock();
    let mut entries = read(root)?;
    entries.insert(slot.to_string(), secret.to_string());
    write(root, &entries)
}

pub(super) fn remove(root: &Path, slot: &str) -> Result<bool, String> {
    let _guard = write_lock();
    let mut entries = read(root)?;
    if entries.remove(slot).is_none() {
        return Ok(false);
    }
    if entries.is_empty() {
        remove_file(root)?;
        return Ok(true);
    }
    write(root, &entries)?;
    Ok(true)
}

fn path(root: &Path) -> PathBuf {
    root.join(FILE_NAME)
}

fn read(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = path(root);
    let metadata = match fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new());
        }
        Err(error) => return Err(format!("cannot inspect the Hutch secret file: {error}")),
    };
    if metadata.len() > MAX_FILE_BYTES {
        return Err("the Hutch secret file is too large".to_string());
    }
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read the Hutch secret file: {error}"))?;
    if text.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| "the Hutch secret file is not valid JSON".to_string())?;
    let object = value
        .as_object()
        .ok_or_else(|| "the Hutch secret file must be a JSON object".to_string())?;
    let mut entries = BTreeMap::new();
    for (slot, secret) in object {
        let secret = secret
            .as_str()
            .ok_or_else(|| "the Hutch secret file contains a non-string secret".to_string())?;
        if !secret.is_empty() {
            entries.insert(slot.clone(), secret.to_string());
        }
    }
    Ok(entries)
}

fn write(root: &Path, entries: &BTreeMap<String, String>) -> Result<(), String> {
    let path = path(root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        restrict(parent, 0o700)?;
    }
    let object: Map<String, Value> = entries
        .iter()
        .map(|(slot, secret)| (slot.clone(), Value::String(secret.clone())))
        .collect();
    let text = format!("{}\n", Value::Object(object));
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    write_private(&temp, &text)?;
    fs::rename(&temp, &path)
        .map_err(|error| format!("cannot finish the Hutch secret file: {error}"))?;
    restrict(&path, 0o600)
}

fn remove_file(root: &Path) -> Result<(), String> {
    match fs::remove_file(path(root)) {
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
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "hutch-desktop-secret-file-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    #[test]
    fn file_fallback_round_trips_and_restricts_permissions() {
        let root = scratch();
        store(&root, "hutch/openrouter", "secret-one").expect("store");
        assert!(exists(&root, "hutch/openrouter").expect("exists"));
        assert!(remove(&root, "hutch/openrouter").expect("remove"));
        assert!(!exists(&root, "hutch/openrouter").expect("exists"));
        store(&root, "hutch/openrouter", "secret-two").expect("store again");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = root.join(FILE_NAME);
            assert_eq!(
                fs::metadata(&file).expect("file").permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupt_file_errors_without_echoing_contents() {
        let root = scratch();
        let file = root.join(FILE_NAME);
        fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        fs::write(&file, "{broken secret-value").expect("write");
        let error = exists(&root, "hutch/openrouter").expect_err("corrupt");
        assert!(!error.contains("secret-value"), "{error}");
        assert!(error.contains("not valid JSON"), "{error}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn concurrent_stores_keep_every_slot_in_one_valid_file() {
        let root = scratch();
        let handles: Vec<_> = (0..8)
            .map(|index| {
                let root = root.clone();
                std::thread::spawn(move || {
                    store(
                        &root,
                        &format!("hutch/slot-{index}"),
                        &format!("secret-{index}"),
                    )
                    .expect("store");
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("thread");
        }
        for index in 0..8 {
            let slot = format!("hutch/slot-{index}");
            assert!(
                exists(&root, &slot).expect("exists"),
                "slot {index} missing"
            );
        }
        let text = fs::read_to_string(root.join(FILE_NAME)).expect("file");
        assert!(serde_json::from_str::<Value>(&text).is_ok(), "valid JSON");
        let _ = fs::remove_dir_all(&root);
    }
}
