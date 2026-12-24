use std::fs;
use std::path::{Component, Path, PathBuf};

/// Hard read cap for HTML entries and non-media assets.
pub(super) const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Streaming cap for local video, audio and subtitle assets.
pub(super) const MAX_MEDIA_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub(super) fn max_bytes_for(path: &Path) -> u64 {
    if super::mime::is_media(path) {
        MAX_MEDIA_BYTES
    } else {
        MAX_FILE_BYTES
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PathError {
    Invalid,
    NotFound,
    TooLarge,
    Forbidden,
}

#[derive(Debug, Clone)]
pub(super) struct Resolved {
    pub absolute: PathBuf,
    pub relative: String,
}

/// Percent-decode exactly once. Malformed escapes and non-UTF-8 bytes are
/// rejected instead of being repaired, so double-encoded traversal cannot
/// become a second decoding pass later.
pub(super) fn percent_decode_once(input: &str) -> Result<String, PathError> {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(PathError::Invalid);
            }
            let high = hex_value(bytes[index + 1]).ok_or(PathError::Invalid)?;
            let low = hex_value(bytes[index + 2]).ok_or(PathError::Invalid)?;
            output.push((high << 4) | low);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).map_err(|_| PathError::Invalid)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Validate a decoded relative request path and split it into segments.
/// Empty paths mean the workspace root directory (resolved to `index.html`).
pub(super) fn decode_relative(raw: &str) -> Result<Vec<String>, PathError> {
    let decoded = percent_decode_once(raw)?;
    if decoded.starts_with('/') {
        return Err(PathError::Invalid);
    }
    if decoded
        .chars()
        .any(|character| character.is_control() || matches!(character, '\\' | ':'))
    {
        return Err(PathError::Invalid);
    }
    let trimmed = decoded.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut segments = Vec::new();
    for segment in trimmed.split('/') {
        validate_segment(segment)?;
        segments.push(segment.to_string());
    }
    Ok(segments)
}

fn validate_segment(segment: &str) -> Result<(), PathError> {
    if segment.is_empty() {
        return Err(PathError::Invalid);
    }
    if segment.starts_with('.') || segment.ends_with('.') || segment.ends_with(' ') {
        return Err(PathError::Forbidden);
    }
    if is_reserved_windows_name(segment) {
        return Err(PathError::Forbidden);
    }
    Ok(())
}

fn is_reserved_windows_name(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || is_numbered_reserved(&stem, "COM")
        || is_numbered_reserved(&stem, "LPT")
}

fn is_numbered_reserved(stem: &str, prefix: &str) -> bool {
    stem.strip_prefix(prefix)
        .is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() && rest != "0")
}

/// Resolve a request path inside the canonical workspace root. Directories
/// serve their own `index.html` only; no listing is ever produced.
pub(super) fn resolve_path(
    workspace_root: &Path,
    app_data_root: Option<&Path>,
    segments: &[String],
) -> Result<Resolved, PathError> {
    let root = fs::canonicalize(workspace_root).map_err(|_| PathError::NotFound)?;
    let mut candidate = root.clone();
    for segment in segments {
        candidate.push(segment);
    }
    let resolved = resolve_candidate(&root, app_data_root, &candidate)?;
    let metadata = fs::metadata(&resolved).map_err(|_| PathError::NotFound)?;
    let (path, metadata) = if metadata.is_dir() {
        let index = resolve_candidate(&root, app_data_root, &resolved.join("index.html"))?;
        let index_meta = fs::metadata(&index).map_err(|_| PathError::NotFound)?;
        if !index_meta.is_file() {
            return Err(PathError::NotFound);
        }
        (index, index_meta)
    } else {
        if !metadata.is_file() {
            return Err(PathError::NotFound);
        }
        (resolved, metadata)
    };
    if metadata.len() > max_bytes_for(&path) {
        return Err(PathError::TooLarge);
    }
    let relative = relative_string(&root, &path)?;
    Ok(Resolved {
        absolute: path,
        relative,
    })
}

/// Resolve the already-known entry path for opening a preview.
pub(super) fn resolve_entry(
    workspace_root: &Path,
    app_data_root: Option<&Path>,
    entry: &Path,
) -> Result<Resolved, PathError> {
    let root = fs::canonicalize(workspace_root).map_err(|_| PathError::NotFound)?;
    let canonical = fs::canonicalize(entry).map_err(|_| PathError::NotFound)?;
    if !path_inside(&canonical, &root) {
        return Err(PathError::Forbidden);
    }
    if app_data_excluded(&canonical, &root, app_data_root) {
        return Err(PathError::Forbidden);
    }
    let relative = relative_string(&root, &canonical)?;
    if relative.split('/').any(|part| part.starts_with('.')) {
        return Err(PathError::Forbidden);
    }
    let metadata = fs::metadata(&canonical).map_err(|_| PathError::NotFound)?;
    if !metadata.is_file() {
        return Err(PathError::NotFound);
    }
    if metadata.len() > max_bytes_for(&canonical) {
        return Err(PathError::TooLarge);
    }
    Ok(Resolved {
        absolute: canonical,
        relative,
    })
}

fn resolve_candidate(
    root: &Path,
    app_data_root: Option<&Path>,
    candidate: &Path,
) -> Result<PathBuf, PathError> {
    let canonical = fs::canonicalize(candidate).map_err(|_| PathError::NotFound)?;
    if !path_inside(&canonical, root) {
        return Err(PathError::Forbidden);
    }
    if app_data_excluded(&canonical, root, app_data_root) {
        return Err(PathError::Forbidden);
    }
    if canonical == root {
        return Ok(canonical);
    }
    let relative = relative_string(root, &canonical)?;
    if relative.split('/').any(|part| part.starts_with('.')) {
        return Err(PathError::Forbidden);
    }
    Ok(canonical)
}

/// The app-data folder is only excluded when it is nested inside the workspace
/// root (workspaces that happen to live under app-data remain previewable
/// because workspace-root confinement already excludes its siblings).
pub(super) fn app_data_excluded(
    candidate: &Path,
    workspace_root: &Path,
    app_data_root: Option<&Path>,
) -> bool {
    let Some(app_data) = app_data_root else {
        return false;
    };
    path_inside(app_data, workspace_root) && path_inside(candidate, app_data)
}

fn relative_string(root: &Path, path: &Path) -> Result<String, PathError> {
    let relative = path.strip_prefix(root).map_err(|_| PathError::Forbidden)?;
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            _ => return Err(PathError::Forbidden),
        }
    }
    if parts.is_empty() {
        return Err(PathError::NotFound);
    }
    Ok(parts.join("/"))
}

/// Canonicalized path comparison, with case-insensitive prefix handling on
/// Windows so an escaped path cannot hide behind drive-letter casing.
pub(super) fn path_inside(candidate: &Path, root: &Path) -> bool {
    if candidate.starts_with(root) {
        return true;
    }
    #[cfg(windows)]
    {
        let candidate = candidate.to_string_lossy().to_lowercase();
        let root = root.to_string_lossy().to_lowercase();
        return candidate == root
            || candidate.starts_with(&format!("{root}\\"))
            || candidate.starts_with(&format!("{root}/"));
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Percent-encode a workspace-relative path for the preview URL. Each segment
/// is encoded independently; `/` separators stay unambiguous.
pub(super) fn encode_relative_path(relative: &str) -> String {
    relative
        .split('/')
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

fn encode_segment(segment: &str) -> String {
    let mut output = String::with_capacity(segment.len());
    for byte in segment.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(*byte as char);
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}
