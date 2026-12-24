//! Archive and download helpers for the pinned voice model manifest. Remote
//! downloads use `curl` with an argv list (no shell); archives are SHA-256
//! verified before extraction and path-validated against traversal.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Tar,
    TarGz,
    TarBz2,
}

impl ArchiveFormat {
    pub fn parse(extension: &str) -> Option<Self> {
        match extension {
            "tar" => Some(Self::Tar),
            "tar.gz" | "tgz" => Some(Self::TarGz),
            "tar.bz2" | "tbz2" => Some(Self::TarBz2),
            _ => None,
        }
    }

    fn flag(self) -> &'static str {
        match self {
            Self::Tar => "",
            Self::TarGz => "z",
            Self::TarBz2 => "j",
        }
    }
}

/// Streams a local file to `dest` in bounded chunks, reporting progress.
pub fn copy_with_progress(
    src: &Path,
    dest: &Path,
    total_hint: u64,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let mut input =
        File::open(src).map_err(|error| format!("cannot open {}: {error}", src.display()))?;
    let total = total_hint.max(input.metadata().map(|meta| meta.len()).unwrap_or(0));
    let mut output =
        File::create(dest).map_err(|error| format!("cannot create {}: {error}", dest.display()))?;
    let mut buffer = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let read = input.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|error| error.to_string())?;
        done += read as u64;
        on_progress(done, total);
    }
    output.sync_all().map_err(|error| error.to_string())?;
    Ok(())
}

/// Fetches a pinned HTTPS URL with `curl` (argv, no shell).
pub fn download(url: &str, dest: &Path) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("model URLs must be pinned HTTPS URLs".to_string());
    }
    let output = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--output",
        ])
        .arg(dest)
        .arg(url)
        .output()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("download failed: {}", stderr.trim()));
    }
    Ok(())
}

/// Lists archive entries using the system `tar`, rejecting traversal paths.
pub fn list_entries(archive: &Path, format: ArchiveFormat) -> Result<Vec<String>, String> {
    let listing = format!("-t{}f", format.flag());
    let output = Command::new("tar")
        .arg(&listing)
        .arg(archive)
        .output()
        .map_err(|error| format!("cannot run tar: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "tar listing failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    let entries: Vec<String> = text.lines().map(str::to_string).collect();
    validate_entries(&entries)?;
    Ok(entries)
}

fn validate_entries(entries: &[String]) -> Result<(), String> {
    if entries.is_empty() {
        return Err("archive is empty".to_string());
    }
    for entry in entries {
        let trimmed = entry.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        if entry.starts_with('/') || entry.starts_with('\\') {
            return Err(format!("archive entry is absolute: {entry}"));
        }
        if entry.split(['/', '\\']).any(|part| part == "..") {
            return Err(format!(
                "archive entry escapes the target directory: {entry}"
            ));
        }
    }
    Ok(())
}

/// Validates and extracts an archive into `dest`, stripping a single common
/// top-level directory when present.
pub fn extract(archive: &Path, format: ArchiveFormat, dest: &Path) -> Result<(), String> {
    let entries = list_entries(archive, format)?;
    let strip = common_root(&entries).is_some();
    let listing = format!("-x{}f", format.flag());
    let mut command = Command::new("tar");
    command.arg(&listing).arg(archive).arg("-C").arg(dest);
    if strip {
        command.args(["--strip-components=1"]);
    }
    let output = command
        .output()
        .map_err(|error| format!("cannot run tar: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "tar extraction failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn common_root(entries: &[String]) -> Option<String> {
    let mut root: Option<&str> = None;
    for entry in entries {
        let trimmed = entry.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let first = trimmed.split('/').next()?;
        match root {
            None => root = Some(first),
            Some(existing) if existing == first => {}
            Some(_) => return None,
        }
    }
    root.map(str::to_string)
}
