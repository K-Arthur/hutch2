use std::fmt;
use std::path::{Path, PathBuf};

use crate::sha256;

pub const ZEROCLAW_VERSION: &str = "0.9.0";
pub const ZEROCLAW_COMMIT: &str = "6c78ba59bce6a3d5079cf0c0310488770e264ad4";
/// The S0.1 source build (x86_64 Linux, default features, no plugin host).
/// Kept so an engine installed from it still verifies; new installs use the
/// official release binary for the host target (`release::RELEASE_ASSETS`).
pub const SOURCE_BUILD_SIZE: u64 = 49_444_960;
pub const SOURCE_BUILD_SHA256: &str =
    "665ea1334c9ca85fd62325dfbbdf88475982f2000cedd5c126bc05d0da715982";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub version: String,
    pub commit: String,
    pub size: u64,
    pub sha256: String,
}

impl Pin {
    /// The engine Hutch expects: the official v0.9.0 release binary for this
    /// target, or the S0.1 source build where upstream publishes none.
    pub fn zeroclaw_spike() -> Self {
        match super::release::host_asset() {
            Some(asset) => Self::release(asset),
            None => Self::source_build(),
        }
    }

    pub fn release(asset: &super::release::ReleaseAsset) -> Self {
        Self {
            version: ZEROCLAW_VERSION.to_string(),
            commit: ZEROCLAW_COMMIT.to_string(),
            size: asset.size,
            sha256: asset.sha256.to_string(),
        }
    }

    pub fn source_build() -> Self {
        Self {
            version: ZEROCLAW_VERSION.to_string(),
            commit: ZEROCLAW_COMMIT.to_string(),
            size: SOURCE_BUILD_SIZE,
            sha256: SOURCE_BUILD_SHA256.to_string(),
        }
    }

    pub fn new(
        version: impl Into<String>,
        commit: impl Into<String>,
        size: u64,
        sha256: &str,
    ) -> Result<Self, PinError> {
        let version = version.into();
        let commit = commit.into();
        if version.trim().is_empty() {
            return Err(PinError::Invalid("version is empty".to_string()));
        }
        if commit.trim().is_empty() {
            return Err(PinError::Invalid("commit is empty".to_string()));
        }
        if size == 0 {
            return Err(PinError::Invalid("size is zero".to_string()));
        }
        if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(PinError::Invalid(
                "sha256 must be 64 hexadecimal characters".to_string(),
            ));
        }
        Ok(Self {
            version,
            commit,
            size,
            sha256: sha256.to_ascii_lowercase(),
        })
    }

    pub fn short_commit(&self) -> &str {
        &self.commit[..self.commit.len().min(12)]
    }

    pub fn binary_name(&self) -> String {
        // The release and the source build share a commit, so the name also
        // carries the hash: installing one never overwrites the other.
        format!("zeroclaw-{}-{}", self.short_commit(), &self.sha256[..8])
    }

    pub fn binary_path(&self, app_data: &Path) -> PathBuf {
        app_data.join("bin").join(self.binary_name())
    }

    pub(crate) fn to_json(&self) -> crate::json::Json {
        use crate::json::Json;
        Json::object(vec![
            ("version", Json::string(&self.version)),
            ("commit", Json::string(&self.commit)),
            ("size", Json::from(self.size)),
            ("sha256", Json::string(&self.sha256)),
        ])
    }

    pub(crate) fn from_json(value: &crate::json::Json) -> Result<Self, PinError> {
        use crate::json::Json;
        let version = value
            .get("version")
            .and_then(Json::as_str)
            .ok_or_else(|| PinError::Invalid("installed pin has no version".to_string()))?;
        let commit = value
            .get("commit")
            .and_then(Json::as_str)
            .ok_or_else(|| PinError::Invalid("installed pin has no commit".to_string()))?;
        let size = value
            .get("size")
            .and_then(Json::as_u64)
            .ok_or_else(|| PinError::Invalid("installed pin has no size".to_string()))?;
        let sha256 = value
            .get("sha256")
            .and_then(Json::as_str)
            .ok_or_else(|| PinError::Invalid("installed pin has no sha256".to_string()))?;
        Self::new(version, commit, size, sha256)
    }

    pub fn verify(&self, path: &Path) -> Result<(), PinError> {
        let metadata = file_metadata(path)?;
        self.verify_metadata(path, &metadata)
    }

    /// Verify an installed binary using the size+mtime digest cache written
    /// after a full verification, so repeated starts stat the file instead of
    /// hashing 49 MB. A stale or missing cache falls back to the full digest.
    pub(crate) fn verify_cached(&self, path: &Path, cache: &Path) -> Result<(), PinError> {
        let metadata = file_metadata(path)?;
        if metadata.len() != self.size {
            return Err(PinError::SizeMismatch {
                path: path.to_path_buf(),
                expected: self.size,
                actual: metadata.len(),
            });
        }
        let stamp = super::pin_cache::stamp(&metadata);
        if super::pin_cache::matches(path, cache, &stamp, &self.sha256) {
            return Ok(());
        }
        self.verify_metadata(path, &metadata)?;
        super::pin_cache::write(path, cache, &stamp, &self.sha256);
        Ok(())
    }

    /// Record a just-installed verified binary in the start cache.
    pub(crate) fn remember(&self, path: &Path, cache: &Path) {
        if let Ok(metadata) = std::fs::metadata(path) {
            let stamp = super::pin_cache::stamp(&metadata);
            super::pin_cache::write(path, cache, &stamp, &self.sha256);
        }
    }

    fn verify_metadata(&self, path: &Path, metadata: &std::fs::Metadata) -> Result<(), PinError> {
        if metadata.len() != self.size {
            return Err(PinError::SizeMismatch {
                path: path.to_path_buf(),
                expected: self.size,
                actual: metadata.len(),
            });
        }
        let actual = sha256::sha256_file(path)
            .map_err(|error| PinError::Io(path.to_path_buf(), error.to_string()))?;
        if actual != self.sha256 {
            return Err(PinError::HashMismatch {
                path: path.to_path_buf(),
                expected: self.sha256.clone(),
                actual,
            });
        }
        Ok(())
    }
}

fn file_metadata(path: &Path) -> Result<std::fs::Metadata, PinError> {
    std::fs::metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            PinError::Missing(path.to_path_buf())
        } else {
            PinError::Io(path.to_path_buf(), error.to_string())
        }
    })
}

#[derive(Debug)]
pub enum PinError {
    Invalid(String),
    Missing(PathBuf),
    SizeMismatch {
        path: PathBuf,
        expected: u64,
        actual: u64,
    },
    HashMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },
    Io(PathBuf, String),
}

impl fmt::Display for PinError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => write!(formatter, "invalid pin: {message}"),
            Self::Missing(path) => {
                write!(formatter, "missing ZeroClaw binary at {}", path.display())
            }
            Self::SizeMismatch {
                path,
                expected,
                actual,
            } => write!(
                formatter,
                "size mismatch for {}: expected {expected} bytes, got {actual}",
                path.display()
            ),
            Self::HashMismatch {
                path,
                expected,
                actual,
            } => write!(
                formatter,
                "sha256 mismatch for {}: expected {expected}, got {actual}",
                path.display()
            ),
            Self::Io(path, message) => {
                write!(formatter, "cannot verify {}: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for PinError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spike_pin_is_well_formed() {
        let pin = Pin::zeroclaw_spike();
        assert_eq!(pin.sha256.len(), 64);
        assert_eq!(pin.short_commit(), "6c78ba59bce6");
        let source = Pin::source_build();
        assert_eq!(source.size, 49_444_960);
        assert_eq!(source.binary_name(), "zeroclaw-6c78ba59bce6-665ea133");
        let release = Pin::release(&super::super::release::RELEASE_ASSETS[0]);
        assert_eq!(release.binary_name(), "zeroclaw-6c78ba59bce6-6fe61f4c");
    }

    #[test]
    fn rejects_bad_hashes() {
        assert!(Pin::new("1", "abc", 10, "xyz").is_err());
        assert!(Pin::new("", "abc", 10, &"0".repeat(64)).is_err());
        assert!(Pin::new("1", "abc", 0, &"0".repeat(64)).is_err());
    }
}
