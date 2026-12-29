//! Redacted approval screenshots: PNG bytes under
//! `<app-data>/computer/screenshots/`, mode 0600, kept seven days, never
//! synced or exported. Approval records carry only the metadata.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use hutch_policy::is_expired;

use super::backend;
use crate::json::Json;
use crate::sha256::sha256_hex;
use crate::time::{add_seconds, unix_millis};

/// How long a computer approval picture stays on this computer.
pub const RETENTION_DAYS: u64 = 7;
pub const RETENTION_SECONDS: u64 = RETENTION_DAYS * 24 * 3_600;
const RETENTION_MS: i64 = (RETENTION_SECONDS * 1_000) as i64;
/// Matches the provider image cap so a picture can never be a hiding place.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;
static COUNTER: AtomicU64 = AtomicU64::new(1);

/// Metadata recorded on the approval alongside the artifact id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub artifact_id: String,
    pub sha256: String,
    pub bytes: usize,
    pub width: u32,
    pub height: u32,
    pub expires_at: String,
}

impl Metadata {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("artifact_id", Json::string(&self.artifact_id)),
            ("sha256", Json::string(&self.sha256)),
            ("bytes", Json::from(self.bytes as u64)),
            ("width", Json::from(self.width)),
            ("height", Json::from(self.height)),
            ("mime", Json::string("image/png")),
            ("expires_at", Json::string(&self.expires_at)),
            ("redacted", Json::from(true)),
        ])
    }
}

pub fn dir(app_data: &Path) -> PathBuf {
    backend::computer_dir(app_data).join("screenshots")
}

pub fn valid_id(artifact_id: &str) -> bool {
    !artifact_id.is_empty()
        && artifact_id.len() <= 80
        && artifact_id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn next_id() -> String {
    format!(
        "shot-{}-{}",
        unix_millis(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Reserves a new artifact id and its final PNG path. Nothing is written yet;
/// agent-browser writes the screenshot to this path, then `register` checks it.
pub fn reserve(app_data: &Path) -> Result<(String, PathBuf), String> {
    let root = backend::private_dir(&dir(app_data))?;
    for _ in 0..8 {
        let id = next_id();
        let path = root.join(format!("{id}.png"));
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((id, path));
            }
            Ok(_) => continue,
            Err(error) => return Err(format!("cannot reserve a screenshot path: {error}")),
        }
    }
    Err("cannot reserve a new screenshot path".to_string())
}

pub fn path_of(app_data: &Path, artifact_id: &str) -> Option<PathBuf> {
    valid_id(artifact_id).then(|| dir(app_data).join(format!("{artifact_id}.png")))
}

/// Checks a screenshot agent-browser saved, sets it private and returns the
/// metadata stored on the approval record.
pub fn register(
    app_data: &Path,
    artifact_id: &str,
    path: &Path,
    now: &str,
) -> Result<Metadata, String> {
    let expected = path_of(app_data, artifact_id)
        .ok_or_else(|| "the screenshot artifact id is malformed".to_string())?;
    if expected != path {
        return Err("the screenshot path is outside the computer store".to_string());
    }
    let meta = std::fs::symlink_metadata(path)
        .map_err(|error| format!("cannot inspect screenshot: {error}"))?;
    if !meta.file_type().is_file() {
        return Err("the screenshot is not a regular file".to_string());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("cannot read screenshot: {error}"))?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(format!(
            "the screenshot is {} bytes; the limit is {MAX_BYTES}",
            bytes.len()
        ));
    }
    let (width, height) = png_dimensions(&bytes)?;
    backend::set_mode(path, 0o600)?;
    let expires_at = add_seconds(now, RETENTION_SECONDS)
        .ok_or_else(|| "the screenshot expiry could not be computed".to_string())?;
    Ok(Metadata {
        artifact_id: artifact_id.to_string(),
        sha256: sha256_hex(&bytes),
        bytes: bytes.len(),
        width,
        height,
        expires_at,
    })
}

/// Reads one screenshot if its artifact exists, is a regular file, matches the
/// SHA-256 recorded on the approval, and its expiry has not passed. Anything
/// else answers `None`.
pub fn read(
    app_data: &Path,
    artifact_id: &str,
    expires_at: &str,
    expected_sha256: &str,
    now: &str,
) -> Option<Vec<u8>> {
    let path = path_of(app_data, artifact_id)?;
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    if is_expired(expires_at, now) {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    if meta.len() > MAX_BYTES as u64 {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    if bytes.len() > MAX_BYTES || expected_sha256.is_empty() {
        return None;
    }
    (sha256_hex(&bytes) == expected_sha256).then_some(bytes)
}

/// Removes screenshots older than seven days; called when the computer service
/// starts and whenever one is captured.
pub fn sweep(app_data: &Path) {
    sweep_at(app_data, unix_millis() as i64);
}

fn sweep_at(app_data: &Path, now_ms: i64) {
    let root = dir(app_data);
    let Ok(entries) = std::fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("png") {
            continue;
        }
        let modified = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(now_ms);
        if now_ms.saturating_sub(modified) > RETENTION_MS {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn png_dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return Err("the screenshot is not a PNG with an IHDR header".to_string());
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(format!(
            "the screenshot {width}x{height} is outside the image limits"
        ));
    }
    Ok((width, height))
}

/// Test helper: a valid 24-byte PNG header with the given dimensions.
#[cfg(test)]
fn fixture_png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 2, 0, 0, 0]);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hutch-shot-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn screenshots_are_saved_private_and_checked_as_png() {
        let root = temp("register");
        let (id, path) = reserve(&root).expect("reserve");
        let png = fixture_png(1280, 720);
        std::fs::write(&path, &png).expect("write");
        let meta = register(&root, &id, &path, "2026-12-28T12:00:00Z").expect("register");
        assert_eq!((meta.width, meta.height), (1280, 720));
        assert_eq!(meta.bytes, png.len());
        assert_eq!(meta.expires_at, "2027-01-04T12:00:00Z");
        assert!(meta.sha256.len() == 64);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let bytes = read(
            &root,
            &id,
            &meta.expires_at,
            &meta.sha256,
            "2026-12-28T13:00:00Z",
        )
        .expect("read");
        assert_eq!(bytes, png);
        assert!(
            read(
                &root,
                &id,
                &meta.expires_at,
                &"b".repeat(64),
                "2026-12-28T13:00:00Z"
            )
            .is_none(),
            "a changed file is not served"
        );
        assert!(
            read(
                &root,
                &id,
                &meta.expires_at,
                &meta.sha256,
                "2027-01-05T00:00:00Z"
            )
            .is_none()
        );
        assert!(!path.exists(), "expired files are removed");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn malformed_ids_paths_and_bytes_never_enter_the_store() {
        let root = temp("refuse");
        let (id, path) = reserve(&root).expect("reserve");
        std::fs::write(&path, b"not a png").expect("write");
        assert!(register(&root, &id, &path, "2026-12-28T12:00:00Z").is_err());
        assert!(path_of(&root, "../escape").is_none());
        assert!(path_of(&root, "Shot-1").is_none());
        let other = root.join("other.png");
        std::fs::write(&other, fixture_png(10, 10)).expect("write");
        assert!(register(&root, &id, &other, "2026-12-28T12:00:00Z").is_err());
        assert!(png_dimensions(&fixture_png(9000, 10)).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn old_screenshots_are_swept_after_seven_days() {
        let root = temp("sweep");
        let keep = dir(&root);
        backend::private_dir(&keep).expect("dir");
        let old = keep.join("shot-old.png");
        let fresh = keep.join("shot-new.png");
        std::fs::write(&old, fixture_png(10, 10)).expect("old");
        std::fs::write(&fresh, fixture_png(10, 10)).expect("fresh");
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("clock")
            .as_millis() as i64;
        // A file's mtime is now, so sweeping at now + 8 days removes it.
        sweep_at(&root, now + 8 * 24 * 60 * 60 * 1000);
        assert!(!old.exists() && !fresh.exists());
        std::fs::write(&fresh, fixture_png(10, 10)).expect("fresh");
        sweep_at(&root, now + 60_000);
        assert!(fresh.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn expired_by_approval_metadata_is_not_served() {
        let root = temp("expiry");
        let (id, path) = reserve(&root).expect("reserve");
        std::fs::write(&path, fixture_png(10, 10)).expect("write");
        let meta = register(&root, &id, &path, "2026-12-28T12:00:00Z").expect("register");
        assert!(!is_expired(&meta.expires_at, "2027-01-04T11:59:59Z"));
        assert!(is_expired(&meta.expires_at, "2027-01-04T12:00:00Z"));
        let _ = std::fs::remove_dir_all(root);
    }
}
