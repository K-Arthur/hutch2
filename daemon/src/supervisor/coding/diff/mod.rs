pub mod artifact;
pub mod hunks;
pub mod snapshot;

use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::sha256;
use crate::supervisor::coding::CodingError;
use crate::supervisor::coding::settings::RunDirs;

pub use artifact::{FileChange, PolicyOutcome, build_changes};
pub use snapshot::Snapshot;

pub fn apply_changes(
    _workspace: &Path,
    dirs: &RunDirs,
    changes: &mut [FileChange],
    snapshot: &Snapshot,
) -> Result<(), CodingError> {
    for change in changes.iter_mut() {
        if change.applied || !policy_allows_apply(change.policy.as_ref()) {
            continue;
        }
        match apply_change(dirs, change, snapshot) {
            Ok(()) => {
                change.applied = true;
            }
            Err(error) => {
                change.error = Some(error.message);
            }
        }
    }
    Ok(())
}

fn policy_allows_apply(policy: Option<&PolicyOutcome>) -> bool {
    policy.is_some_and(|policy| matches!(policy.final_state.as_str(), "allowed" | "approved"))
}

fn apply_change(
    dirs: &RunDirs,
    change: &mut FileChange,
    snapshot: &Snapshot,
) -> Result<(), CodingError> {
    if let Some(error) = &change.error {
        return Err(CodingError::new("apply_failed", error.clone()));
    }
    let target = PathBuf::from(&change.path);
    let old = baseline_bytes(change, snapshot)?;
    verify_hash(
        change.old_sha256.as_deref(),
        old.as_deref(),
        "baseline",
        &change.display_path,
    )?;
    if change.change == "deleted" {
        remove_target(&target)?;
        return Ok(());
    }
    let old_text = old
        .as_deref()
        .map(|bytes| {
            std::str::from_utf8(bytes)
                .map_err(|_| CodingError::new("apply_failed", "baseline target is not UTF-8 text"))
        })
        .transpose()?
        .unwrap_or("");
    let new_text = hunks::apply_hunks(old_text, &change.hunks)?;
    verify_hash(
        change.new_sha256.as_deref(),
        Some(new_text.as_bytes()),
        "new",
        &change.display_path,
    )?;
    if !change.inside_workspace {
        backup_outside(dirs, &target, old.as_deref())?;
    }
    write_target(&target, new_text.as_bytes())?;
    Ok(())
}

fn baseline_bytes(
    change: &FileChange,
    snapshot: &Snapshot,
) -> Result<Option<Vec<u8>>, CodingError> {
    if change.inside_workspace {
        Ok(snapshot.files.get(&change.display_path).cloned())
    } else {
        let target = PathBuf::from(&change.path);
        match std::fs::read(&target) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(CodingError::new(
                "apply_failed",
                format!("cannot read {}: {error}", target.display()),
            )),
        }
    }
}

fn verify_hash(
    expected: Option<&str>,
    bytes: Option<&[u8]>,
    label: &str,
    display: &str,
) -> Result<(), CodingError> {
    let actual = bytes.map(sha256::sha256_hex);
    if actual.as_deref() != expected {
        return Err(CodingError::new(
            "apply_failed",
            format!("{label} hash mismatch for {display}; refusing to overwrite changed bytes"),
        ));
    }
    Ok(())
}

fn remove_target(target: &Path) -> Result<(), CodingError> {
    match std::fs::remove_file(target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(CodingError::new(
            "apply_failed",
            format!("cannot delete {}: {error}", target.display()),
        )),
    }
}

fn write_target(target: &Path, bytes: &[u8]) -> Result<(), CodingError> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CodingError::new(
                "apply_failed",
                format!("cannot create {}: {error}", parent.display()),
            )
        })?;
    }
    let text = String::from_utf8_lossy(bytes);
    crate::supervisor::paths::write_atomic(target, &text).map_err(|error| {
        CodingError::new(
            "apply_failed",
            format!("cannot write {}: {error}", target.display()),
        )
    })
}

fn backup_path(dirs: &RunDirs, target: &Path) -> PathBuf {
    let key = sha256::sha256_hex(target.to_string_lossy().as_bytes());
    dirs.outside_baseline_dir.join(format!("{key}.bak"))
}

fn backup_outside(dirs: &RunDirs, target: &Path, old: Option<&[u8]>) -> Result<(), CodingError> {
    let path = backup_path(dirs, target);
    if let Some(bytes) = old {
        std::fs::create_dir_all(&dirs.outside_baseline_dir).map_err(|error| {
            CodingError::new(
                "apply_failed",
                format!("cannot create outside baseline dir: {error}"),
            )
        })?;
        std::fs::write(&path, bytes).map_err(|error| {
            CodingError::new(
                "apply_failed",
                format!("cannot back up outside target: {error}"),
            )
        })?;
    } else {
        std::fs::create_dir_all(&dirs.outside_baseline_dir).map_err(|error| {
            CodingError::new(
                "apply_failed",
                format!("cannot create outside baseline dir: {error}"),
            )
        })?;
        let marker = path.with_extension("missing");
        std::fs::write(marker, b"").map_err(|error| {
            CodingError::new(
                "apply_failed",
                format!("cannot mark outside created file: {error}"),
            )
        })?;
    }
    Ok(())
}

pub fn discard_changes(
    workspace: &Path,
    dirs: &RunDirs,
    changes: &[FileChange],
) -> Result<(), CodingError> {
    snapshot::restore(workspace, &dirs.baseline_dir)?;
    for change in changes.iter().filter(|change| !change.inside_workspace) {
        let target = PathBuf::from(&change.path);
        let backup = backup_path(dirs, &target);
        let marker = backup.with_extension("missing");
        if backup.exists() {
            let bytes = std::fs::read(&backup).map_err(|error| {
                CodingError::new(
                    "discard_failed",
                    format!("cannot read outside backup: {error}"),
                )
            })?;
            write_target(&target, &bytes)?;
        } else if marker.exists() {
            remove_target(&target)?;
        }
    }
    Ok(())
}

pub fn change_list_from_artifact(artifact: &Json) -> Result<Vec<FileChange>, CodingError> {
    let files = artifact
        .get("files")
        .and_then(Json::as_array)
        .ok_or_else(|| CodingError::new("backend_error", "artifact has no files array"))?;
    files
        .iter()
        .map(|item| {
            FileChange::from_json(item).map_err(|error| CodingError::new("backend_error", error))
        })
        .collect()
}

pub fn render_patch(changes: &[FileChange]) -> String {
    let mut patch = String::new();
    for change in changes {
        if !change.hunks.is_empty() {
            patch.push_str(&hunks::render_patch(&change.display_path, &change.hunks));
        }
    }
    patch
}

#[allow(clippy::too_many_arguments)]
pub fn artifact_json(
    artifact_id: &str,
    run_id: &str,
    session_id: &str,
    bot_id: &str,
    chat_id: &str,
    workspace: &str,
    created_at: &str,
    summary: &str,
    changes: &[FileChange],
    blocked_commands: &[Json],
) -> Json {
    Json::object(vec![
        ("artifact_kind", Json::string("coding_diff")),
        ("artifact_id", Json::string(artifact_id)),
        ("run_id", Json::string(run_id)),
        ("session_id", Json::string(session_id)),
        ("bot_id", Json::string(bot_id)),
        ("chat_id", Json::string(chat_id)),
        ("workspace", Json::string(workspace)),
        ("created_at", Json::string(created_at)),
        ("summary", Json::string(summary)),
        (
            "files",
            Json::Array(changes.iter().map(FileChange::to_json).collect()),
        ),
        ("patch", Json::string(render_patch(changes))),
        ("blocked_commands", Json::Array(blocked_commands.to_vec())),
        ("state", Json::string("pending_approval")),
    ])
}

pub fn write_artifacts(dirs: &RunDirs, artifact: &Json, patch: &str) -> Result<(), CodingError> {
    let text = format!("{artifact}\n");
    crate::supervisor::paths::write_atomic(&dirs.diff_json, &text).map_err(io_error)?;
    crate::supervisor::paths::write_atomic(&dirs.diff_patch, patch).map_err(io_error)?;
    Ok(())
}

fn io_error(error: std::io::Error) -> CodingError {
    CodingError::new(
        "backend_error",
        format!("cannot write diff artifact: {error}"),
    )
}

pub fn applied_state(changes: &[FileChange]) -> &'static str {
    if changes.iter().all(|change| change.applied) {
        "applied"
    } else if changes.iter().any(|change| change.applied) {
        "partially_applied"
    } else {
        "rejected"
    }
}
