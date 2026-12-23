use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::json::{self, Json};

/// Size, modification-time and change stamp for a verified binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FileStamp {
    pub len: u64,
    pub modified: String,
    pub changed: String,
}

pub(super) fn cache_path(binaries_dir: &Path, binary: &Path) -> PathBuf {
    let name = binary
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("zeroclaw");
    binaries_dir.join(format!("{name}.verified.json"))
}

pub(super) fn stamp(metadata: &fs::Metadata) -> FileStamp {
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| format!("{}.{}", duration.as_secs(), duration.subsec_nanos()))
        .unwrap_or_else(|| "unknown".to_string());
    FileStamp {
        len: metadata.len(),
        modified,
        changed: change_stamp(metadata),
    }
}

#[cfg(unix)]
fn change_stamp(metadata: &fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!(
        "{}:{}:{}:{}",
        metadata.dev(),
        metadata.ino(),
        metadata.ctime(),
        metadata.ctime_nsec()
    )
}

#[cfg(not(unix))]
fn change_stamp(_metadata: &fs::Metadata) -> String {
    String::new()
}

pub(super) fn matches(
    binary: &Path,
    cache: &Path,
    stamp: &FileStamp,
    expected_sha256: &str,
) -> bool {
    let Ok(text) = fs::read_to_string(cache) else {
        return false;
    };
    let Ok(value) = json::parse(&text) else {
        return false;
    };
    value.get("path").and_then(Json::as_str) == Some(&binary.to_string_lossy())
        && value.get("size").and_then(Json::as_u64) == Some(stamp.len)
        && value.get("modified").and_then(Json::as_str) == Some(stamp.modified.as_str())
        && value.get("changed").and_then(Json::as_str) == Some(stamp.changed.as_str())
        && value.get("sha256").and_then(Json::as_str) == Some(expected_sha256)
}

pub(super) fn write(binary: &Path, cache: &Path, stamp: &FileStamp, expected_sha256: &str) {
    let value = Json::object(vec![
        ("path", Json::string(binary.to_string_lossy())),
        ("size", Json::from(stamp.len)),
        ("modified", Json::string(&stamp.modified)),
        ("changed", Json::string(&stamp.changed)),
        ("sha256", Json::string(expected_sha256)),
    ]);
    let _ = super::paths::write_atomic(cache, &value.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sha256;
    use crate::supervisor::Pin;

    fn temp_dir(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "hutch-pin-cache-{name}-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn cache_matches_mtime_and_size_and_invalidates_on_change() {
        let dir = temp_dir("invalidate");
        let binary = dir.join("zeroclaw-test");
        fs::write(&binary, b"abc").expect("write binary");
        let digest = sha256::sha256_file(&binary).expect("hash");
        let pin = Pin::new("1", "abc", 3, &digest).expect("pin");
        let cache = cache_path(&dir, &binary);
        pin.verify_cached(&binary, &cache).expect("first verify");
        assert!(cache.exists(), "verify must write the cache stamp");
        pin.verify_cached(&binary, &cache).expect("cached verify");
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(&binary, b"xyz").expect("tamper binary");
        let error = pin
            .verify_cached(&binary, &cache)
            .expect_err("tampered binary must be rejected");
        assert!(matches!(
            error,
            crate::supervisor::pin::PinError::HashMismatch { .. }
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_rejects_same_size_rewrite_when_mtime_is_restored() {
        use std::io::Write;
        let dir = temp_dir("restored-mtime");
        let binary = dir.join("zeroclaw-test");
        fs::write(&binary, b"abc").expect("write binary");
        let digest = sha256::sha256_file(&binary).expect("hash");
        let pin = Pin::new("1", "abc", 3, &digest).expect("pin");
        let cache = cache_path(&dir, &binary);
        let original = fs::metadata(&binary)
            .expect("metadata")
            .modified()
            .expect("modified");
        pin.verify_cached(&binary, &cache).expect("first verify");
        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .open(&binary)
            .expect("open");
        file.write_all(b"xyz").expect("tamper binary");
        file.set_times(fs::FileTimes::new().set_modified(original))
            .expect("restore mtime");
        drop(file);
        let error = pin
            .verify_cached(&binary, &cache)
            .expect_err("restored-mtime tamper must be rejected");
        assert!(matches!(
            error,
            crate::supervisor::pin::PinError::HashMismatch { .. }
        ));
        let _ = fs::remove_dir_all(&dir);
    }
}
