//! Skill folder caps shared by the draft validator and the on-disk loader.

use std::path::Path;

pub const MAX_FILES: usize = 64;
pub const MAX_FILE_BYTES: usize = 512 * 1024;
pub const MAX_TOTAL_BYTES: usize = 1024 * 1024;
pub const MAX_PATH_CHARS: usize = 200;

/// Validate a relative POSIX path that must stay inside a skill folder.
pub fn validate_path(path: &str) -> Result<(), String> {
    if path.is_empty() || path.chars().count() > MAX_PATH_CHARS {
        return Err("skill file path must be between 1 and 200 characters".to_string());
    }
    if path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return Err(format!("skill file path {path} must be relative POSIX"));
    }
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part == ".git" {
            return Err(format!("skill file path {path} escapes the skill folder"));
        }
    }
    Ok(())
}

pub fn slash_path(path: &Path) -> Result<String, String> {
    let parts: Vec<String> = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_string())
        .collect();
    if parts.is_empty() {
        return Err("empty relative path in skill folder".to_string());
    }
    let joined = parts.join("/");
    validate_path(&joined)?;
    Ok(joined)
}

pub fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
