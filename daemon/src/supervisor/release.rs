//! ZeroClaw's official v0.9.0 release binaries, pinned per target.
//!
//! Upstream builds these from the same commit as the source build in S0.1,
//! adds `plugins-wasm-cranelift` (the plugin host), runs a plugin from every
//! archive that carries the host before publishing, and attests the release's
//! `SHA256SUMS`. The hashes below were read from that file and from the
//! binary inside each archive on December 28, 2026; they are Hutch's trust
//! anchor, so a download is checked against them and never against anything
//! the network sends.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const RELEASE_BASE: &str =
    "https://github.com/zeroclaw-labs/zeroclaw/releases/download/v0.9.0/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub target: &'static str,
    pub archive: &'static str,
    pub archive_sha256: &'static str,
    /// The engine's name inside the archive.
    pub binary: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub const RELEASE_ASSETS: [ReleaseAsset; 5] = [
    ReleaseAsset {
        target: "x86_64-unknown-linux-gnu",
        archive: "zeroclaw-x86_64-unknown-linux-gnu.tar.gz",
        archive_sha256: "ce9cdfd3d419ff2ee668b0741d4cea41eaee9c637c6f590c3faf3e37b6507db9",
        binary: "zeroclaw",
        size: 77_982_920,
        sha256: "6fe61f4c0288e355081a0a93619b51e7ce572412be99c2e8fb0a59244e0b496b",
    },
    ReleaseAsset {
        target: "aarch64-unknown-linux-gnu",
        archive: "zeroclaw-aarch64-unknown-linux-gnu.tar.gz",
        archive_sha256: "f1ac85a2b2d35943bcc4ef651f8f99f47905ba10ff2c6db24b4bdd9fff75808d",
        binary: "zeroclaw",
        size: 56_827_872,
        sha256: "9a6b49ed65a6baed4835c171b9cdf7a51615e4f15fbc4245e52c03ec2d33fcd9",
    },
    ReleaseAsset {
        target: "aarch64-apple-darwin",
        archive: "zeroclaw-aarch64-apple-darwin.tar.gz",
        archive_sha256: "c6f15e56babdb84935135551b4562b3f2c4ef20149fab3d8ab571c4cb3ae8422",
        binary: "zeroclaw",
        size: 43_561_424,
        sha256: "65dd2f1e903966ef60b41f1aa196fae85f21aa5aabf1bbf7ed692650375230f2",
    },
    ReleaseAsset {
        target: "x86_64-apple-darwin",
        archive: "zeroclaw-x86_64-apple-darwin.tar.gz",
        archive_sha256: "9cccccf646d03da29557a47184223b8b790a2422aef55a522c7319a261b1cef7",
        binary: "zeroclaw",
        size: 65_437_168,
        sha256: "cfce159869addd8926597f56cf93f21a40df5644e32f3e0ea626abf6de2d038d",
    },
    ReleaseAsset {
        target: "x86_64-pc-windows-msvc",
        archive: "zeroclaw-x86_64-pc-windows-msvc.zip",
        archive_sha256: "f81fd10b8663c22b3f7c66e622f5f7249a2404a6973c32a5bd7f4af86a2afd6d",
        binary: "zeroclaw.exe",
        size: 65_562_624,
        sha256: "484246ddde3cd13a7c0d3c3a14bf6db6d4be0ceeec78e20625fc19219b007221",
    },
];

/// The target triple this daemon was built for, as release archives name it.
pub fn host_target() -> &'static str {
    if cfg!(all(
        target_arch = "x86_64",
        target_os = "linux",
        target_env = "gnu"
    )) {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(
        target_arch = "aarch64",
        target_os = "linux",
        target_env = "gnu"
    )) {
        "aarch64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_arch = "x86_64", target_os = "macos")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(
        target_arch = "x86_64",
        target_os = "windows",
        target_env = "msvc"
    )) {
        "x86_64-pc-windows-msvc"
    } else {
        "unsupported"
    }
}

pub fn asset_for(target: &str) -> Option<&'static ReleaseAsset> {
    RELEASE_ASSETS.iter().find(|asset| asset.target == target)
}

pub fn host_asset() -> Option<&'static ReleaseAsset> {
    asset_for(host_target())
}

/// Downloads `asset` into a fresh folder under `work`, checks the archive's
/// SHA-256, takes out only the engine binary and returns its path. The caller
/// installs it with the pin, which checks the binary's size and SHA-256.
pub fn fetch(asset: &ReleaseAsset, work: &Path) -> Result<PathBuf, String> {
    let dir = work.join(format!(".download-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let archive = dir.join(asset.archive);
    let url = format!("{RELEASE_BASE}{}", asset.archive);
    let status = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-time", "900", "--max-filesize", "300000000"])
        .arg("--output")
        .arg(&archive)
        .arg(&url)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !status.success() {
        return Err(format!("download of {url} failed ({status})"));
    }
    unpack(asset, &archive, &dir)
}

/// Checks `archive` against the pinned archive hash, then takes out only the
/// engine binary into `dir` and returns its path. `tar` reads both the
/// `.tar.gz` and the Windows `.zip` (bsdtar ships with Windows 10 and later).
pub fn unpack(asset: &ReleaseAsset, archive: &Path, dir: &Path) -> Result<PathBuf, String> {
    check_archive(asset, archive)?;
    let status = Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dir)
        .arg(asset.binary)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("cannot run tar: {e}"))?;
    let binary = dir.join(asset.binary);
    if !status.success() || !binary.is_file() {
        return Err(format!("{} has no {}", asset.archive, asset.binary));
    }
    Ok(binary)
}

/// An installer ships the engine as ZeroClaw's own release archive, because
/// packaging tools rewrite loose binaries (the AppImage builder patches every
/// ELF file it finds) and that would break the pinned hash. When `source` is
/// this target's pinned archive, it is checked and unpacked into a fresh
/// folder under `work`, and that folder is returned for the caller to remove
/// after installing. Any other `source` is used as it is.
pub fn binary_from_source(
    source: &Path,
    work: &Path,
) -> Result<(PathBuf, Option<PathBuf>), String> {
    let Some(asset) = host_asset() else {
        return Ok((source.to_path_buf(), None));
    };
    if source.file_name().and_then(|name| name.to_str()) != Some(asset.archive) {
        return Ok((source.to_path_buf(), None));
    }
    let dir = work.join(format!(".unpack-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    match unpack(asset, source, &dir) {
        Ok(binary) => Ok((binary, Some(dir))),
        Err(error) => {
            let _ = fs::remove_dir_all(&dir);
            Err(error)
        }
    }
}

/// The archive must match the pinned hash before anything in it is read.
pub fn check_archive(asset: &ReleaseAsset, archive: &Path) -> Result<(), String> {
    let actual = crate::sha256::sha256_file(archive).map_err(|e| e.to_string())?;
    if actual != asset.archive_sha256 {
        return Err(format!(
            "{} has SHA-256 {actual}, expected {}",
            asset.archive, asset.archive_sha256
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_asset_is_well_formed_and_named_for_its_target() {
        for asset in RELEASE_ASSETS {
            assert!(asset.archive.contains(asset.target), "{asset:?}");
            for hash in [asset.archive_sha256, asset.sha256] {
                assert_eq!(hash.len(), 64);
                assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
            }
            assert!(asset.size > 0);
        }
        assert!(host_asset().is_some(), "no release for {}", host_target());
    }

    #[test]
    fn a_plain_binary_source_is_used_as_it_is() {
        let work = std::env::temp_dir().join(format!("hutch-src-{}", std::process::id()));
        let source = work.join("zeroclaw");
        let (binary, cleanup) = binary_from_source(&source, &work).unwrap();
        assert_eq!(binary, source);
        assert_eq!(cleanup, None);
    }

    #[test]
    fn a_pinned_archive_with_the_wrong_hash_is_refused_and_leaves_nothing() {
        let work = std::env::temp_dir().join(format!("hutch-unpack-{}", std::process::id()));
        let _ = fs::remove_dir_all(&work);
        fs::create_dir_all(&work).unwrap();
        let archive = work.join(host_asset().unwrap().archive);
        fs::write(&archive, b"not the release").unwrap();
        let error = binary_from_source(&archive, &work).unwrap_err();
        assert!(error.contains("SHA-256"), "{error}");
        let left: Vec<_> = fs::read_dir(&work).unwrap().collect();
        assert_eq!(left.len(), 1, "only the archive itself remains");
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn an_archive_with_the_wrong_hash_is_refused() {
        let path =
            std::env::temp_dir().join(format!("hutch-release-{}.tar.gz", std::process::id()));
        fs::write(&path, b"not the release").unwrap();
        let error = check_archive(&RELEASE_ASSETS[0], &path).unwrap_err();
        assert!(error.contains("expected ce9cdfd3"), "{error}");
        let _ = fs::remove_file(&path);
    }
}
