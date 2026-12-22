use std::path::Path;

use crate::json::Json;
use crate::policy::Approval;
use crate::sha256::sha256_hex;
use crate::skills::{self, validate_draft, validate_draft_path};
use crate::store::Store;

use super::apply_skill::{apply_memory_edit, apply_new_skill, apply_skill_edit};
use super::draft_edit::{read_existing_text, validate_memory_file};
use super::error::ProposalError;
use super::records::{field, optional_field};

/// Verifies that a pending proposal can still be applied against the current
/// disk state before an approval decision is recorded.
pub fn verify_ready(app_data: &Path, proposed: &Json) -> Result<(), ProposalError> {
    if let Some(run_id) = field(proposed, "run_id")
        && crate::policy::carve_out::is_private_run_id(&run_id)
    {
        return Err(private_refusal());
    }
    match field(proposed, "kind").as_deref() {
        Some("new_skill") => verify_new_skill(app_data, proposed),
        Some("skill_edit") => verify_skill_edit(app_data, proposed),
        Some("memory_edit") => verify_memory_edit(app_data, proposed),
        _ => Err(failed("proposal record has an unknown kind")),
    }
}

/// Applies an approved proposal and returns a short disposition detail.
pub fn apply(
    app_data: &Path,
    store: &Store,
    approval: &Approval,
    proposed: &Json,
) -> Result<String, ProposalError> {
    if let Some(run_id) = field(proposed, "run_id")
        && crate::policy::carve_out::is_private_run_id(&run_id)
    {
        return Err(private_refusal());
    }
    if crate::policy::carve_out::is_private_run_id(&approval.run_id) {
        return Err(private_refusal());
    }
    verify_ready(app_data, proposed)?;
    match field(proposed, "kind").as_deref() {
        Some("new_skill") => apply_new_skill(app_data, store, approval, proposed),
        Some("skill_edit") => apply_skill_edit(app_data, store, approval, proposed),
        Some("memory_edit") => apply_memory_edit(app_data, store, approval, proposed),
        _ => Err(failed("proposal record has an unknown kind")),
    }
}

fn private_refusal() -> ProposalError {
    ProposalError::new(
        "private_proposal_refused",
        "a private run cannot propose skills or memory edits; nothing was saved",
    )
}

fn verify_new_skill(app_data: &Path, proposed: &Json) -> Result<(), ProposalError> {
    let skill_id =
        field(proposed, "skill_id").ok_or_else(|| failed("new skill proposal has no skill_id"))?;
    skills::validate_skill_id(&skill_id).map_err(failed)?;
    let destination = skills::skill_dir(app_data, &skill_id);
    if destination.symlink_metadata().is_ok() {
        return Err(ProposalError::new(
            "skill_exists",
            format!("skill {skill_id} already exists on disk"),
        ));
    }
    let files = raw_files(proposed)?;
    let pairs: Vec<(String, String)> = files
        .iter()
        .map(|(path, content, _)| (path.clone(), content.clone()))
        .collect();
    validate_draft(&skill_id, &pairs).map_err(failed)?;
    for (_, content, digest) in &files {
        if sha256_hex(content.as_bytes()) != *digest {
            return Err(failed("draft content does not match its stored sha256"));
        }
    }
    Ok(())
}

fn verify_skill_edit(app_data: &Path, proposed: &Json) -> Result<(), ProposalError> {
    let skill_id = field(proposed, "skill_id").ok_or_else(|| failed("missing skill_id"))?;
    let relative = field(proposed, "path").ok_or_else(|| failed("missing edit path"))?;
    validate_draft_path(&relative).map_err(failed)?;
    let target = skills::skill_dir(app_data, &skill_id).join(&relative);
    verify_target(&target, optional_field(proposed, "old_sha256").as_deref())
}

fn verify_memory_edit(app_data: &Path, proposed: &Json) -> Result<(), ProposalError> {
    let file = field(proposed, "file").ok_or_else(|| failed("missing memory file"))?;
    validate_memory_file(&file).map_err(|error| failed(error.message))?;
    let target = app_data.join(&file);
    verify_target(&target, optional_field(proposed, "old_sha256").as_deref())
}

fn verify_target(target: &Path, old_sha: Option<&str>) -> Result<(), ProposalError> {
    let current = read_existing_text(target).map_err(|error| failed(error.message))?;
    let actual = current.as_ref().map(|text| sha256_hex(text.as_bytes()));
    if actual.as_deref() != old_sha {
        return Err(ProposalError::new(
            "proposal_stale",
            "the target changed since the proposal was parked; refusing to overwrite",
        ));
    }
    Ok(())
}

pub(super) fn raw_files(proposed: &Json) -> Result<Vec<(String, String, String)>, ProposalError> {
    let items = proposed
        .get("files")
        .and_then(Json::as_array)
        .ok_or_else(|| failed("proposal record has no files"))?;
    items
        .iter()
        .map(|item| {
            let path = field(item, "path").ok_or_else(|| failed("proposal file has no path"))?;
            let content =
                field(item, "content").ok_or_else(|| failed("proposal file has no content"))?;
            let digest =
                field(item, "sha256").ok_or_else(|| failed("proposal file has no sha256"))?;
            Ok((path, content, digest))
        })
        .collect()
}

pub(super) fn failed(message: impl Into<String>) -> ProposalError {
    ProposalError::new("proposal_apply_failed", message)
}
