//! On-disk cache of the FFmpeg engine inspection.
//!
//! Every `hutch-media` host process is short-lived, and inspecting the engine
//! costs four process spawns (`ffmpeg -version`, `ffprobe -version`,
//! `-encoders`, `-hwaccels`) of roughly 150-400 ms each on a busy machine. The
//! result depends only on the two binaries, so it is cached under a key built
//! from each binary's path, size, mtime and SHA-256. The hashes are recomputed
//! on every call (a few milliseconds), so a swapped binary can never hit a
//! stale entry, and entries also expire after a day.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::EngineResult;
use crate::pin::ToolInfo;
use crate::proc::sha256_file;

const SCHEMA: u32 = 1;
const MAX_AGE_SECS: u64 = 24 * 60 * 60;
const FILE_NAME: &str = "engine-inspection.json";

/// Everything the engine inspection learns by spawning the tools.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Inspection {
    pub ffmpeg: ToolInfo,
    pub ffprobe: ToolInfo,
    pub encoders: Vec<String>,
    pub hwaccels: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    schema: u32,
    key: String,
    saved_at: u64,
    inspection: Inspection,
}

/// Identity of the two binaries: changes whenever either is replaced.
pub fn key(ffmpeg: &Path, ffprobe: &Path) -> EngineResult<String> {
    let mut hasher = Sha256::new();
    for tool in [ffmpeg, ffprobe] {
        let meta = fs::metadata(tool).ok();
        let modified = meta
            .as_ref()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |age| age.as_nanos());
        let length = meta.as_ref().map_or(0, fs::Metadata::len);
        hasher.update(format!(
            "{}|{length}|{modified}|{}\n",
            tool.display(),
            sha256_file(tool)?
        ));
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn entry_path(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |age| age.as_secs())
}

/// The cached inspection for `key`, or `None` on any miss: absent, unreadable,
/// corrupt, a different schema or key, or older than a day.
pub fn load(dir: &Path, key: &str) -> Option<Inspection> {
    let text = fs::read_to_string(entry_path(dir)).ok()?;
    let entry: Entry = serde_json::from_str(&text).ok()?;
    let fresh = now_secs().saturating_sub(entry.saved_at) < MAX_AGE_SECS;
    (entry.schema == SCHEMA && entry.key == key && fresh).then_some(entry.inspection)
}

/// Atomically replace the cache entry (write a sibling temp file, then rename).
pub fn store(dir: &Path, key: &str, inspection: &Inspection) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let entry = Entry {
        schema: SCHEMA,
        key: key.to_string(),
        saved_at: now_secs(),
        inspection: inspection.clone(),
    };
    let body = serde_json::to_vec(&entry).map_err(io::Error::other)?;
    let temp = dir.join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
    fs::write(&temp, body)?;
    fs::rename(&temp, entry_path(dir)).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "hutch-engine-cache-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tool(name: &str) -> ToolInfo {
        ToolInfo {
            path: format!("/usr/bin/{name}"),
            version: "n9.1".to_string(),
            version_line: format!("{name} version n9.1"),
            sha256: "ab".repeat(32),
        }
    }

    fn sample() -> Inspection {
        Inspection {
            ffmpeg: tool("ffmpeg"),
            ffprobe: tool("ffprobe"),
            encoders: vec!["libx264".to_string(), "h264_nvenc".to_string()],
            hwaccels: vec!["vaapi".to_string()],
        }
    }

    #[test]
    fn stored_inspection_is_returned_for_the_same_key_only() {
        let dir = Dir::new();
        store(&dir.0, "key-a", &sample()).unwrap();
        assert_eq!(load(&dir.0, "key-a"), Some(sample()));
        assert_eq!(load(&dir.0, "key-b"), None, "another binary must miss");
    }

    #[test]
    fn corrupt_missing_stale_and_foreign_schema_entries_all_miss() {
        let dir = Dir::new();
        assert_eq!(load(&dir.0, "k"), None, "absent");
        fs::write(entry_path(&dir.0), b"{not json").unwrap();
        assert_eq!(load(&dir.0, "k"), None, "corrupt");
        let write = |schema: u32, saved_at: u64| {
            let entry = Entry {
                schema,
                key: "k".to_string(),
                saved_at,
                inspection: sample(),
            };
            fs::write(entry_path(&dir.0), serde_json::to_vec(&entry).unwrap()).unwrap();
        };
        write(SCHEMA, now_secs() - MAX_AGE_SECS - 5);
        assert_eq!(load(&dir.0, "k"), None, "older than a day");
        write(SCHEMA + 1, now_secs());
        assert_eq!(load(&dir.0, "k"), None, "unknown schema");
        write(SCHEMA, now_secs());
        assert!(load(&dir.0, "k").is_some(), "control: fresh entry hits");
    }

    #[test]
    fn key_changes_when_a_binary_is_replaced() {
        let dir = Dir::new();
        let (ffmpeg, ffprobe) = (dir.0.join("ffmpeg"), dir.0.join("ffprobe"));
        fs::write(&ffmpeg, b"one").unwrap();
        fs::write(&ffprobe, b"probe").unwrap();
        let before = key(&ffmpeg, &ffprobe).unwrap();
        assert_eq!(before, key(&ffmpeg, &ffprobe).unwrap(), "stable");
        fs::write(&ffmpeg, b"two!").unwrap();
        assert_ne!(before, key(&ffmpeg, &ffprobe).unwrap(), "ffmpeg swapped");
    }

    #[test]
    fn store_leaves_no_temp_files_behind() {
        let dir = Dir::new();
        store(&dir.0, "k", &sample()).unwrap();
        let names: Vec<String> = fs::read_dir(&dir.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec![FILE_NAME.to_string()]);
    }
}
