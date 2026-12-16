use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::sha256;
use crate::supervisor::coding::CodingError;

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub files: BTreeMap<String, Vec<u8>>,
}

pub fn capture(workspace: &Path, baseline_dir: &Path) -> Result<Snapshot, CodingError> {
    std::fs::create_dir_all(baseline_dir).map_err(|error| {
        CodingError::new(
            "backend_error",
            format!(
                "cannot create baseline dir {}: {error}",
                baseline_dir.display()
            ),
        )
    })?;
    let current = current_files(workspace)?;
    let mut manifest = Vec::new();
    for (path, bytes) in &current {
        let target = baseline_dir.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io_error)?;
        }
        std::fs::write(&target, bytes).map_err(io_error)?;
        manifest.push(Json::object(vec![
            ("path", Json::string(path)),
            ("sha256", Json::string(sha256::sha256_hex(bytes))),
            ("size", Json::from(bytes.len())),
        ]));
    }
    let document = Json::object(vec![("files", Json::Array(manifest))]);
    crate::supervisor::paths::write_atomic(
        &baseline_dir.join("baseline.json"),
        &document.to_string(),
    )
    .map_err(io_error)?;
    Ok(Snapshot { files: current })
}

pub fn load(baseline_dir: &Path) -> Result<Snapshot, CodingError> {
    let text = std::fs::read_to_string(baseline_dir.join("baseline.json")).map_err(io_error)?;
    let value = json::parse(&text).map_err(|error| {
        CodingError::new(
            "backend_error",
            format!("baseline manifest is malformed: {error}"),
        )
    })?;
    let entries = value
        .get("files")
        .and_then(Json::as_array)
        .ok_or_else(|| CodingError::new("backend_error", "baseline manifest has no files"))?;
    let mut files = BTreeMap::new();
    for entry in entries {
        let path = entry
            .get("path")
            .and_then(Json::as_str)
            .ok_or_else(|| CodingError::new("backend_error", "baseline entry has no path"))?;
        let bytes = std::fs::read(baseline_dir.join(path)).map_err(io_error)?;
        files.insert(path.to_string(), bytes);
    }
    Ok(Snapshot { files })
}

pub fn current_files(workspace: &Path) -> Result<BTreeMap<String, Vec<u8>>, CodingError> {
    let mut relative = Vec::new();
    collect_files(workspace, Path::new(""), &mut relative)?;
    relative.sort();
    let mut files = BTreeMap::new();
    for path in relative {
        let bytes = std::fs::read(workspace.join(&path)).map_err(io_error)?;
        files.insert(path, bytes);
    }
    Ok(files)
}

pub fn restore(workspace: &Path, baseline_dir: &Path) -> Result<Snapshot, CodingError> {
    let snapshot = load(baseline_dir)?;
    apply_snapshot(workspace, &snapshot)?;
    Ok(snapshot)
}

pub fn apply_snapshot(workspace: &Path, snapshot: &Snapshot) -> Result<(), CodingError> {
    let current = current_files(workspace)?;
    for path in current.keys() {
        if !snapshot.files.contains_key(path) {
            let _ = std::fs::remove_file(workspace.join(path));
        }
    }
    for (path, bytes) in &snapshot.files {
        let target = workspace.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io_error)?;
        }
        std::fs::write(&target, bytes).map_err(io_error)?;
    }
    remove_empty_dirs(workspace)?;
    Ok(())
}

fn collect_files(root: &Path, relative: &Path, out: &mut Vec<String>) -> Result<(), CodingError> {
    let directory = root.join(relative);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_error(error)),
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            if name == ".git" {
                return None;
            }
            Some(entry.path())
        })
        .collect();
    paths.sort();
    for path in paths {
        let file_type = std::fs::symlink_metadata(&path)
            .map_err(io_error)?
            .file_type();
        let next = relative.join(path.file_name().unwrap_or_default());
        if file_type.is_dir() {
            collect_files(root, &next, out)?;
        } else if file_type.is_file() {
            out.push(next.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

fn remove_empty_dirs(root: &Path) -> Result<(), CodingError> {
    let entries = std::fs::read_dir(root).map_err(io_error)?;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if entry.file_name() == ".git" {
            continue;
        }
        let file_type = entry.file_type().map_err(io_error)?;
        if file_type.is_dir() {
            remove_empty_dirs(&path)?;
            let _ = std::fs::remove_dir(&path);
        }
    }
    Ok(())
}

fn io_error(error: std::io::Error) -> CodingError {
    CodingError::new(
        "backend_error",
        format!("workspace snapshot error: {error}"),
    )
}
