//! Atomic durable storage for the phone outbox.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::model::{AnsweredDecision, OutboxItem, validate_item};

pub(crate) const VERSION: u32 = 1;
static FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct OutboxFile {
    #[serde(default)]
    pub(crate) version: u32,
    #[serde(default)]
    pub(crate) next_seq: u64,
    #[serde(default)]
    pub(crate) pending: Vec<OutboxItem>,
    #[serde(default)]
    pub(crate) answered: BTreeMap<String, AnsweredDecision>,
}

/// Path of the durable outbox file inside the app data directory.
pub fn store_path(app_data: &Path) -> PathBuf {
    app_data.join("mobile").join("outbox.json")
}

/// Serialise every mutation of the outbox file in this process.
pub(crate) fn lock() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    FILE_LOCK
        .lock()
        .map_err(|_| "the outbox lock is unavailable".to_string())
}

pub(crate) fn load(app_data: &Path) -> Result<OutboxFile, String> {
    let path = store_path(app_data);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(OutboxFile {
                version: VERSION,
                ..OutboxFile::default()
            });
        }
        Err(error) => return Err(format!("cannot read the outbox: {error}")),
    };
    let file: OutboxFile =
        serde_json::from_str(&text).map_err(|error| format!("outbox is malformed: {error}"))?;
    if file.version != VERSION {
        return Err(format!("outbox version {} is not supported", file.version));
    }
    for item in &file.pending {
        validate_item(item)?;
    }
    let max_seq = file.pending.iter().map(|item| item.seq).max().unwrap_or(0);
    if file.next_seq < max_seq {
        return Err("outbox next sequence is behind its pending items".to_string());
    }
    Ok(file)
}

pub(crate) fn save(app_data: &Path, file: &OutboxFile) -> Result<(), String> {
    let path = store_path(app_data);
    let parent = path
        .parent()
        .ok_or_else(|| "outbox path has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create the outbox folder: {error}"))?;
    let text = serde_json::to_string_pretty(file)
        .map_err(|error| format!("cannot serialize the outbox: {error}"))?;
    let temporary = path.with_extension("json.tmp");
    let mut handle =
        File::create(&temporary).map_err(|error| format!("cannot write the outbox: {error}"))?;
    handle
        .write_all((text + "\n").as_bytes())
        .map_err(|error| format!("cannot write the outbox: {error}"))?;
    handle
        .sync_all()
        .map_err(|error| format!("cannot sync the outbox: {error}"))?;
    drop(handle);
    fs::rename(&temporary, &path).map_err(|error| format!("cannot replace the outbox: {error}"))
}
