//! Pinned voice model catalog, checksum verification, install and removal.
//!
//! The catalog is shared verbatim with the daemon (`voice/models.lock.json`).
//! Models live under `<app-data>/voice/models/<engine>/<id>/`; installs stream
//! into `<app-data>/voice/tmp/`, verify size + SHA-256, path-validate and
//! extract, then write `installed.json` and atomically rename into place.

mod archive;
mod sha256;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use sha256::sha256_file;

const CATALOG_JSON: &str = include_str!("../models.lock.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    pub kind: String,
    pub engine: String,
    pub revision: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
    pub license: String,
    pub archive: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub version: u32,
    pub models: Vec<ModelEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelStatus {
    pub id: String,
    pub kind: String,
    pub engine: String,
    pub revision: String,
    pub installed: bool,
    pub bytes: u64,
    pub license: String,
    pub sha256: String,
    pub source: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub model_id: String,
    pub phase: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelError {
    pub code: String,
    pub message: String,
}

impl ModelError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ModelError {}

pub fn catalog() -> Catalog {
    serde_json::from_str(CATALOG_JSON).unwrap_or(Catalog {
        version: 1,
        models: Vec::new(),
    })
}

pub fn find_model(id: &str) -> Option<ModelEntry> {
    catalog().models.into_iter().find(|entry| entry.id == id)
}

pub fn voice_root(app_data: &Path) -> PathBuf {
    app_data.join("voice")
}

pub fn models_root(app_data: &Path) -> PathBuf {
    voice_root(app_data).join("models")
}

pub fn tmp_dir(app_data: &Path) -> PathBuf {
    voice_root(app_data).join("tmp")
}

pub fn model_dir(app_data: &Path, entry: &ModelEntry) -> PathBuf {
    models_root(app_data).join(&entry.engine).join(&entry.id)
}

pub fn log_path(app_data: &Path) -> PathBuf {
    app_data.join("logs").join("voice.log")
}

pub fn is_installed(app_data: &Path, entry: &ModelEntry) -> bool {
    let dir = model_dir(app_data, entry);
    dir.join("installed.json").is_file() && dir.is_dir()
}

pub fn status(app_data: &Path) -> Vec<ModelStatus> {
    catalog()
        .models
        .into_iter()
        .map(|entry| ModelStatus {
            installed: is_installed(app_data, &entry),
            id: entry.id,
            kind: entry.kind,
            engine: entry.engine,
            revision: entry.revision,
            bytes: entry.bytes,
            license: entry.license,
            sha256: entry.sha256,
            source: entry.source,
            url: entry.url,
        })
        .collect()
}

/// Resolves an installed model directory by explicit id or by kind (first
/// installed entry of that kind).
pub fn resolve_installed(
    app_data: &Path,
    kind: &str,
    id: Option<&str>,
) -> Option<(ModelEntry, PathBuf)> {
    if let Some(id) = id {
        let entry = find_model(id)?;
        if entry.kind != kind || !is_installed(app_data, &entry) {
            return None;
        }
        let dir = model_dir(app_data, &entry);
        return Some((entry, dir));
    }
    catalog()
        .models
        .into_iter()
        .find(|entry| entry.kind == kind && is_installed(app_data, entry))
        .map(|entry| {
            let dir = model_dir(app_data, &entry);
            (entry, dir)
        })
}

pub fn cleanup_tmp(app_data: &Path) {
    let dir = tmp_dir(app_data);
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
}

struct Cleanup {
    paths: Vec<PathBuf>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for path in &self.paths {
            if path.is_dir() {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
}

/// Installs a model from a local archive path or the pinned HTTPS URL.
pub fn install_model(
    app_data: &Path,
    id: &str,
    source: Option<&Path>,
    mut progress: impl FnMut(ProgressEvent),
) -> Result<ModelStatus, ModelError> {
    let entry =
        find_model(id).ok_or_else(|| ModelError::new("voice_model_unknown", "unknown model id"))?;
    let format = archive::ArchiveFormat::parse(&entry.archive)
        .ok_or_else(|| ModelError::new("voice_model_invalid", "unsupported archive format"))?;
    let tmp = tmp_dir(app_data);
    fs::create_dir_all(&tmp)
        .map_err(|error| ModelError::new("voice_model_io", error.to_string()))?;
    let partial = tmp.join(format!("{id}.{}.partial", std::process::id()));
    let staging = tmp.join(format!("{id}.{}.stage", std::process::id()));
    let _cleanup = Cleanup {
        paths: vec![partial.clone(), staging.clone()],
    };
    let result = install_inner(
        app_data,
        &entry,
        format,
        source,
        &partial,
        &staging,
        &mut progress,
    );
    match result {
        Ok(()) => {
            let status = status(app_data)
                .into_iter()
                .find(|status| status.id == id)
                .ok_or_else(|| {
                    ModelError::new("voice_model_missing", "model vanished after install")
                })?;
            progress(ProgressEvent {
                model_id: id.to_string(),
                phase: "installed".to_string(),
                bytes_done: entry.bytes,
                bytes_total: entry.bytes,
                message: None,
            });
            Ok(status)
        }
        Err(error) => {
            progress(ProgressEvent {
                model_id: id.to_string(),
                phase: "failed".to_string(),
                bytes_done: 0,
                bytes_total: entry.bytes,
                message: Some(error.message.clone()),
            });
            Err(error)
        }
    }
}

fn install_inner(
    app_data: &Path,
    entry: &ModelEntry,
    format: archive::ArchiveFormat,
    source: Option<&Path>,
    partial: &Path,
    staging: &Path,
    progress: &mut dyn FnMut(ProgressEvent),
) -> Result<(), ModelError> {
    emit(progress, &entry.id, "downloading", 0, entry.bytes, None);
    match source {
        Some(path) => {
            let mut last = 0u64;
            archive::copy_with_progress(path, partial, entry.bytes, &mut |done, total| {
                if done.saturating_sub(last) >= 1_048_576 || done == total {
                    last = done;
                    emit(
                        progress,
                        &entry.id,
                        "downloading",
                        done,
                        total.max(entry.bytes),
                        None,
                    );
                }
            })
            .map_err(|message| ModelError::new("voice_model_download_failed", message))?;
        }
        None => {
            archive::download(&entry.url, partial)
                .map_err(|message| ModelError::new("voice_model_download_failed", message))?;
        }
    }
    verify_checksum(entry, partial, progress)?;
    emit(progress, &entry.id, "extracting", 0, entry.bytes, None);
    fs::create_dir_all(staging)
        .map_err(|error| ModelError::new("voice_model_io", error.to_string()))?;
    archive::extract(partial, format, staging)
        .map_err(|message| ModelError::new("voice_model_extract_failed", message))?;
    write_installed_manifest(staging, entry)?;
    let final_dir = model_dir(app_data, entry);
    if let Some(parent) = final_dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| ModelError::new("voice_model_io", error.to_string()))?;
    }
    if final_dir.exists() {
        fs::remove_dir_all(&final_dir)
            .map_err(|error| ModelError::new("voice_model_io", error.to_string()))?;
    }
    fs::rename(staging, &final_dir)
        .map_err(|error| ModelError::new("voice_model_io", error.to_string()))
}

fn verify_checksum(
    entry: &ModelEntry,
    partial: &Path,
    progress: &mut dyn FnMut(ProgressEvent),
) -> Result<(), ModelError> {
    emit(progress, &entry.id, "verifying", 0, entry.bytes, None);
    let actual_bytes = fs::metadata(partial)
        .map_err(|error| ModelError::new("voice_model_io", error.to_string()))?
        .len();
    if actual_bytes != entry.bytes {
        return Err(ModelError::new(
            "voice_model_checksum_failed",
            format!("expected {} bytes, got {actual_bytes}", entry.bytes),
        ));
    }
    let digest = sha256_file(partial)
        .map_err(|error| ModelError::new("voice_model_io", error.to_string()))?;
    if digest != entry.sha256 {
        return Err(ModelError::new(
            "voice_model_checksum_failed",
            format!("expected sha256 {}, got {digest}", entry.sha256),
        ));
    }
    emit(
        progress,
        &entry.id,
        "verifying",
        entry.bytes,
        entry.bytes,
        None,
    );
    Ok(())
}

fn write_installed_manifest(staging: &Path, entry: &ModelEntry) -> Result<(), ModelError> {
    let installed_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let manifest = serde_json::json!({
        "id": entry.id,
        "engine": entry.engine,
        "revision": entry.revision,
        "sha256": entry.sha256,
        "bytes": entry.bytes,
        "license": entry.license,
        "source": entry.source,
        "installed_at": installed_at,
    });
    let text = serde_json::to_string_pretty(&manifest)
        .map_err(|error| ModelError::new("voice_model_io", error.to_string()))?;
    fs::write(staging.join("installed.json"), text)
        .map_err(|error| ModelError::new("voice_model_io", error.to_string()))
}

fn emit(
    progress: &mut dyn FnMut(ProgressEvent),
    id: &str,
    phase: &str,
    done: u64,
    total: u64,
    message: Option<String>,
) {
    progress(ProgressEvent {
        model_id: id.to_string(),
        phase: phase.to_string(),
        bytes_done: done,
        bytes_total: total,
        message,
    });
}

pub fn remove_model(app_data: &Path, id: &str) -> Result<(), ModelError> {
    let entry =
        find_model(id).ok_or_else(|| ModelError::new("voice_model_unknown", "unknown model id"))?;
    let dir = model_dir(app_data, &entry);
    if !dir.exists() {
        return Ok(());
    }
    fs::remove_dir_all(&dir).map_err(|error| ModelError::new("voice_model_io", error.to_string()))
}

#[cfg(test)]
mod tests;
