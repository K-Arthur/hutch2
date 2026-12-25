use std::fs;
use std::path::{Path, PathBuf};

use crate::attachments;
use crate::setup;

use super::PreviewError;
use super::mime;
use super::paths::{self, MAX_FILE_BYTES, PathError};

/// Canonical, confined entry chosen for a preview or source read.
pub(super) struct Entry {
    pub workspace_root: PathBuf,
    pub app_data_root: Option<PathBuf>,
    pub absolute: PathBuf,
    pub relative: String,
}

fn outside_error() -> PreviewError {
    PreviewError::new(
        "outside_workspace",
        "Only files inside your workspace can preview; open this one in your browser.",
    )
}

fn no_workspace_error() -> PreviewError {
    PreviewError::new("no_workspace", "Choose a workspace folder first.")
}

fn too_large_error() -> PreviewError {
    PreviewError::new(
        "too_large",
        "This file is larger than 32 MiB, so it cannot preview.",
    )
}

fn missing_error() -> PreviewError {
    PreviewError::new("missing", "That file is no longer available.")
}

fn not_previewable_error() -> PreviewError {
    PreviewError::new("not_previewable", "Only HTML files can preview here.")
}

/// Resolve a Files `file_id` to a confined HTML entry. Attachments outside the
/// configured workspace, drafts, non-HTML files, missing files and oversized
/// files are refused with plain-language reasons and no absolute path.
pub(super) fn resolve_file(app_data: &Path, file_id: &str) -> Result<Entry, PreviewError> {
    let path = attachment_path(app_data, file_id)?;
    let workspace_text = setup::read_workspace(app_data)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(no_workspace_error)?;
    let workspace = canonical_workspace(Path::new(&workspace_text))?;
    let candidate = fs::canonicalize(&path).map_err(|_| missing_error())?;
    if !paths::path_inside(&candidate, &workspace) {
        return Err(outside_error());
    }
    if !mime::is_html(&candidate) {
        return Err(not_previewable_error());
    }
    let metadata = fs::metadata(&candidate).map_err(|_| missing_error())?;
    if !metadata.is_file() {
        return Err(missing_error());
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(too_large_error());
    }
    let app_root = fs::canonicalize(app_data).ok();
    if let Some(app) = &app_root
        && paths::app_data_excluded(&candidate, &workspace, Some(app))
    {
        return Err(outside_error());
    }
    let resolved = paths::resolve_entry(&workspace, app_root.as_deref(), &candidate)
        .map_err(|error| map_path_error(error, false))?;
    Ok(Entry {
        workspace_root: workspace,
        app_data_root: app_root,
        absolute: resolved.absolute,
        relative: resolved.relative,
    })
}

fn attachment_path(app_data: &Path, file_id: &str) -> Result<PathBuf, PreviewError> {
    if file_id.starts_with("draft-") {
        return Err(PreviewError::new(
            "not_previewable",
            "Drafts are Markdown files and do not preview as HTML.",
        ));
    }
    let path = attachments::path_for(app_data, file_id)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| PreviewError::new("missing", "That file is not available."))?;
    Ok(PathBuf::from(path))
}

fn canonical_workspace(path: &Path) -> Result<PathBuf, PreviewError> {
    let canonical = fs::canonicalize(path).map_err(|_| no_workspace_error())?;
    let metadata = fs::metadata(&canonical).map_err(|_| no_workspace_error())?;
    if !metadata.is_dir() {
        return Err(no_workspace_error());
    }
    Ok(canonical)
}

pub(super) fn map_path_error(error: PathError, entry: bool) -> PreviewError {
    match error {
        PathError::TooLarge => too_large_error(),
        PathError::NotFound => missing_error(),
        PathError::Invalid | PathError::Forbidden => {
            if entry {
                outside_error()
            } else {
                PreviewError::new(
                    "forbidden",
                    "That path is outside the previewable workspace files.",
                )
            }
        }
    }
}

pub(super) fn is_html_path(path: &Path) -> bool {
    mime::is_html(path)
}

/// Resolve either an attachment `file_id` or a workspace-relative media/image
/// path strictly confined inside the canonical workspace root.
pub(super) fn resolve_workspace_media(
    app_data: &Path,
    target: &str,
) -> Result<Entry, PreviewError> {
    let workspace_text = setup::read_workspace(app_data)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(no_workspace_error)?;
    let workspace = canonical_workspace(Path::new(&workspace_text))?;
    let app_root = fs::canonicalize(app_data).ok();
    let candidate = match attachments::path_for(app_data, target) {
        Some(path) if !path.trim().is_empty() => {
            fs::canonicalize(path).map_err(|_| missing_error())?
        }
        _ => {
            let segments =
                paths::decode_relative(target).map_err(|error| map_path_error(error, true))?;
            let resolved = paths::resolve_path(&workspace, app_root.as_deref(), &segments)
                .map_err(|error| map_path_error(error, false))?;
            resolved.absolute
        }
    };
    if !paths::path_inside(&candidate, &workspace) {
        return Err(outside_error());
    }
    if let Some(app) = &app_root
        && paths::app_data_excluded(&candidate, &workspace, Some(app))
    {
        return Err(outside_error());
    }
    if !mime::is_previewable_media(&candidate) {
        return Err(PreviewError::new(
            "not_media",
            "Only video, audio, subtitle and image files can preview here.",
        ));
    }
    let resolved = paths::resolve_entry(&workspace, app_root.as_deref(), &candidate)
        .map_err(|error| map_path_error(error, false))?;
    Ok(Entry {
        workspace_root: workspace,
        app_data_root: app_root,
        absolute: resolved.absolute,
        relative: resolved.relative,
    })
}

/// A QC contact sheet: a PNG inside `<app-data>/media/qc`, and nothing else. The
/// folder itself is the served root, so no request can step out of it.
pub(super) fn resolve_qc_frame(app_data: &Path, target: &str) -> Result<Entry, PreviewError> {
    let qc_root =
        fs::canonicalize(app_data.join("media").join("qc")).map_err(|_| missing_error())?;
    let candidate = fs::canonicalize(target).map_err(|_| missing_error())?;
    if !paths::path_inside(&candidate, &qc_root) {
        return Err(PreviewError::new(
            "outside_qc",
            "Only delivery-check frames can open here.",
        ));
    }
    let is_png = candidate
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
    if !is_png {
        return Err(PreviewError::new(
            "not_media",
            "Only QC frame images can open here.",
        ));
    }
    let resolved = paths::resolve_entry(&qc_root, None, &candidate)
        .map_err(|error| map_path_error(error, false))?;
    Ok(Entry {
        workspace_root: qc_root,
        app_data_root: None,
        absolute: resolved.absolute,
        relative: resolved.relative,
    })
}
