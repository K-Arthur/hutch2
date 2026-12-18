//! Durable per-run server-sent-event cursors for the mobile shell.
//!
//! The watch thread keeps the last applied `run_seq` in memory for reconnects
//! inside one process, and this store persists the same cursor per run so an
//! app restart resumes after what the phone already saw. Files live under
//! `<app data>/mobile/streams/<run_id>.json` and are written atomically.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct CursorFile {
    run_id: String,
    last_seq: u32,
}

/// Durable cursor handle for one watched run.
pub struct StreamCursor {
    dir: Option<PathBuf>,
    run_id: String,
}

impl StreamCursor {
    /// Build a cursor handle; `None` keeps the in-memory-only behaviour used
    /// by host tests that call [`crate::watch::follow_once`] directly.
    pub fn new(dir: Option<PathBuf>, run_id: String) -> Self {
        Self { dir, run_id }
    }

    /// Stored cursor for this run, or 0 when no cursor has been written yet.
    pub fn load(&self) -> Result<u32, String> {
        match &self.dir {
            Some(dir) => load(dir, &self.run_id),
            None => Ok(0),
        }
    }

    /// Persist the last applied sequence after the event has been accepted.
    pub fn record(&self, seq: u32) -> Result<(), String> {
        match &self.dir {
            Some(dir) => save(dir, &self.run_id, seq),
            None => Ok(()),
        }
    }
}

/// Path of one run's persisted cursor file.
pub fn cursor_path(app_data: &Path, run_id: &str) -> PathBuf {
    app_data
        .join("mobile")
        .join("streams")
        .join(format!("{run_id}.json"))
}

/// Load one run's stored cursor; missing files read as 0.
pub fn load(app_data: &Path, run_id: &str) -> Result<u32, String> {
    validate_run_id(run_id)?;
    let path = cursor_path(app_data, run_id);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(format!("cannot read the run cursor: {error}")),
    };
    let file: CursorFile =
        serde_json::from_str(&text).map_err(|error| format!("run cursor is malformed: {error}"))?;
    if file.run_id != run_id {
        return Err("run cursor belongs to another run".to_string());
    }
    Ok(file.last_seq)
}

/// Persist one run's cursor atomically so a kill mid-write cannot corrupt it.
pub fn save(app_data: &Path, run_id: &str, last_seq: u32) -> Result<(), String> {
    validate_run_id(run_id)?;
    let path = cursor_path(app_data, run_id);
    let parent = path
        .parent()
        .ok_or_else(|| "cursor path has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create the cursor folder: {error}"))?;
    let text = serde_json::to_string_pretty(&CursorFile {
        run_id: run_id.to_string(),
        last_seq,
    })
    .map_err(|error| format!("cannot serialize the run cursor: {error}"))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text + "\n")
        .map_err(|error| format!("cannot write the run cursor: {error}"))?;
    fs::rename(&temporary, &path).map_err(|error| format!("cannot replace the run cursor: {error}"))
}

/// Remove every stored stream cursor, used when the phone is unpaired.
pub fn clear(app_data: &Path) -> Result<(), String> {
    let dir = app_data.join("mobile").join("streams");
    match fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot clear the stream cursors: {error}")),
    }
}

fn validate_run_id(run_id: &str) -> Result<(), String> {
    let valid = !run_id.is_empty()
        && run_id.len() <= 128
        && run_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if valid {
        Ok(())
    } else {
        Err("the run id is malformed".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(1);

    fn temp_dir() -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("hutch-mobile-cursors-{}-{id}", std::process::id()))
    }

    #[test]
    fn cursor_survives_reload_and_rejects_tampering() {
        let dir = temp_dir();
        assert_eq!(load(&dir, "run-1").expect("missing cursor"), 0);
        save(&dir, "run-1", 11).expect("save");
        save(&dir, "run-1", 12).expect("overwrite");
        assert_eq!(load(&dir, "run-1").expect("load"), 12);
        let path = cursor_path(&dir, "run-1");
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        value["run_id"] = serde_json::json!("run-2");
        fs::write(&path, value.to_string()).expect("write");
        assert!(load(&dir, "run-1").is_err());
        fs::write(&path, "not json").expect("write");
        assert!(load(&dir, "run-1").is_err());
        assert!(save(&dir, "../run", 1).is_err());
        assert!(load(&dir, "../run").is_err());
        clear(&dir).expect("clear");
        assert_eq!(load(&dir, "run-1").expect("cleared"), 0);
        clear(&dir).expect("clear again");
        let _ = fs::remove_dir_all(dir);
    }
}
