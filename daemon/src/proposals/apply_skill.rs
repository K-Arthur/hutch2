use std::path::Path;

use crate::json::Json;
use crate::policy::Approval;
use crate::skills;
use crate::store::Store;

use super::apply::{failed, raw_files};
use super::apply_record::record_skill_write;
use super::draft_edit::read_existing_text;
use super::error::ProposalError;
use super::records::{field, field_bool, optional_field};

pub(super) fn apply_new_skill(
    app_data: &Path,
    store: &Store,
    approval: &Approval,
    proposed: &Json,
) -> Result<String, ProposalError> {
    let skill_id = field(proposed, "skill_id").ok_or_else(|| failed("missing skill_id"))?;
    let files = raw_files(proposed)?;
    let staging = stage_new_skill(app_data, proposed, &files)?;
    let destination = skills::skill_dir(app_data, &skill_id);
    if destination.symlink_metadata().is_ok() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(ProposalError::new("skill_exists", "skill appeared on disk"));
    }
    if let Err(error) = std::fs::rename(&staging, &destination) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(failed(format!(
            "cannot move staged skill into place: {error}"
        )));
    }
    let _ = std::fs::remove_dir(staging.parent().unwrap_or(&staging));
    if let Err(error) = skills::load_skill(app_data, &skill_id) {
        let _ = std::fs::remove_dir_all(&destination);
        return Err(failed(format!("written skill did not load: {error}")));
    }
    let target = field(proposed, "target").unwrap_or_else(|| format!("skills/{skill_id}"));
    record_skill_write(store, approval, proposed, "skill.write", &target, "created");
    Ok(format!("wrote new skill {skill_id} at {target}"))
}

fn stage_new_skill(
    app_data: &Path,
    proposed: &Json,
    files: &[(String, String, String)],
) -> Result<std::path::PathBuf, ProposalError> {
    let proposal_id = field(proposed, "proposal_id").unwrap_or_default();
    let skills_root = skills::skills_dir(app_data);
    std::fs::create_dir_all(&skills_root).map_err(|error| failed(error.to_string()))?;
    let staging_root = app_data.join("proposal-staging");
    std::fs::create_dir_all(&staging_root).map_err(|error| failed(error.to_string()))?;
    let staging = staging_root.join(&proposal_id);
    if staging.symlink_metadata().is_ok() {
        return Err(failed("proposal staging directory already exists"));
    }
    std::fs::create_dir_all(&staging).map_err(|error| failed(error.to_string()))?;
    if let Err(error) = write_staged(&staging, files) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }
    Ok(staging)
}

fn write_staged(staging: &Path, files: &[(String, String, String)]) -> Result<(), ProposalError> {
    for (relative, content, _) in files {
        skills::validate_draft_path(relative).map_err(failed)?;
        let path = staging.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| failed(error.to_string()))?;
        }
        std::fs::write(&path, content.as_bytes()).map_err(|error| failed(error.to_string()))?;
        make_script_executable(&path, relative);
    }
    Ok(())
}

#[cfg(unix)]
fn make_script_executable(path: &Path, relative: &str) {
    if !relative.starts_with("scripts/") {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_mode(permissions.mode() | 0o755);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

#[cfg(not(unix))]
fn make_script_executable(_path: &Path, _relative: &str) {}

pub(super) fn apply_skill_edit(
    app_data: &Path,
    store: &Store,
    approval: &Approval,
    proposed: &Json,
) -> Result<String, ProposalError> {
    let skill_id = field(proposed, "skill_id").ok_or_else(|| failed("missing skill_id"))?;
    let relative = field(proposed, "path").ok_or_else(|| failed("missing edit path"))?;
    let target = skills::skill_dir(app_data, &skill_id).join(&relative);
    let delete = field_bool(proposed, "delete");
    let before = read_existing_text(&target).map_err(|error| failed(error.message))?;
    if delete {
        std::fs::remove_file(&target).map_err(|error| failed(error.to_string()))?;
        verify_skill_loads(app_data, &skill_id, &target, before.as_deref())?;
    } else {
        let after = optional_field(proposed, "after")
            .ok_or_else(|| failed("skill edit has no new content"))?;
        crate::supervisor::paths::write_atomic(&target, &after)
            .map_err(|error| failed(error.to_string()))?;
        verify_skill_loads(app_data, &skill_id, &target, before.as_deref())?;
    }
    let target_label = field(proposed, "target").unwrap_or(relative);
    let change = if delete { "deleted" } else { "modified" };
    record_skill_write(
        store,
        approval,
        proposed,
        "skill.edit",
        &target_label,
        change,
    );
    Ok(format!("applied skill edit to {target_label}"))
}

fn verify_skill_loads(
    app_data: &Path,
    skill_id: &str,
    target: &Path,
    previous: Option<&str>,
) -> Result<(), ProposalError> {
    if skills::load_skill(app_data, skill_id).is_ok() {
        return Ok(());
    }
    let _ = restore(target, previous);
    Err(failed(
        "edited skill did not load; the write was rolled back",
    ))
}

fn restore(target: &Path, previous: Option<&str>) -> std::io::Result<()> {
    match previous {
        Some(text) => crate::supervisor::paths::write_atomic(target, text),
        None => match std::fs::remove_file(target) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        },
    }
}

pub(super) fn apply_memory_edit(
    app_data: &Path,
    store: &Store,
    approval: &Approval,
    proposed: &Json,
) -> Result<String, ProposalError> {
    let run_id = field(proposed, "run_id").unwrap_or_default();
    let file = field(proposed, "file").ok_or_else(|| failed("missing memory file"))?;
    let after = optional_field(proposed, "after")
        .ok_or_else(|| failed("memory edit has no new content"))?;
    crate::bots::memory::apply_for_run(app_data, store, &run_id, &file, &after, Some(&approval.id))
        .map_err(failed)?;
    Ok(format!("applied memory edit to {file}"))
}
