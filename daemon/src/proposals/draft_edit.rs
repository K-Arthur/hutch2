use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::bots::memory;
use crate::json::Json;
use crate::sha256::sha256_hex;
use crate::skills::{self, Skill, validate_draft, validate_draft_path};

use super::diff::{ArtifactInput, Change, artifact_json, change_json};
use super::draft::{BuildInput, EditData, Prepared};
use super::error::ProposalError;
use super::request::ProposalKind;

struct SkillState {
    relative: String,
    display: String,
    target: PathBuf,
    before: Option<String>,
    after: Option<String>,
    delete: bool,
}

pub(super) fn build_skill_edit(input: BuildInput<'_>) -> Result<Prepared, ProposalError> {
    let skill_id = input.request.skill_id.clone().unwrap_or_default();
    let skill = skills::load_skill(input.app_data, &skill_id)
        .map_err(|_| ProposalError::new("unknown_skill", format!("unknown skill {skill_id}")))?;
    let state = skill_state(&input, &skill)?;
    let (json, patch) = change_json(Change {
        path_abs: &state.target.to_string_lossy(),
        display: &state.display,
        kind: change_name(&state.before, &state.after),
        old: state.before.as_deref(),
        new: state.after.as_deref(),
    });
    let summary = if state.delete {
        format!("Propose deleting {}", state.display)
    } else {
        format!("Propose edit to {}", state.display)
    };
    let diff = artifact_json(ArtifactInput {
        artifact_id: input.proposal_id,
        run_id: &input.request.run_id,
        bot_id: input.bot_id,
        created_at: input.now,
        summary: &summary,
        files: &[json],
        patch: &patch,
    });
    Ok(edit_prepared(
        &input,
        ProposalKind::SkillEdit,
        Some(skill_id),
        state.display.clone(),
        state.target.to_string_lossy().to_string(),
        summary,
        patch,
        diff,
        edit_data(
            Some(state.relative),
            None,
            &state.before,
            &state.after,
            state.delete,
        ),
    ))
}

fn skill_state(input: &BuildInput<'_>, skill: &Skill) -> Result<SkillState, ProposalError> {
    let request = input.request;
    let relative = request.skill_path.clone().unwrap_or_default();
    validate_draft_path(&relative).map_err(invalid)?;
    let target = skill.path.join(&relative);
    let before = read_existing_text(&target)?;
    let delete = request.delete;
    if delete && relative == "SKILL.md" {
        return Err(invalid("a skill edit may not delete SKILL.md"));
    }
    if delete && before.is_none() {
        return Err(invalid(format!("skill file {relative} does not exist")));
    }
    let after = if delete {
        None
    } else {
        Some(request.content.clone().unwrap_or_default())
    };
    if before == after {
        return Err(invalid("the proposal makes no change to the skill file"));
    }
    let pairs = rebuild_pairs(skill, &relative, after.as_deref());
    validate_draft(&skill.id, &pairs)
        .map_err(|error| ProposalError::new("invalid_draft", error))?;
    Ok(SkillState {
        display: format!("skills/{}/{}", skill.id, relative),
        relative,
        target,
        before,
        after,
        delete,
    })
}

pub(super) fn build_memory_edit(input: BuildInput<'_>) -> Result<Prepared, ProposalError> {
    let request = input.request;
    let file = memory_target_file(&input)?;
    let target = input.app_data.join(&file);
    let before = read_existing_text(&target)?;
    let after = Some(request.content.clone().unwrap_or_default());
    if before == after {
        return Err(invalid("the proposal makes no change to the memory file"));
    }
    let (json, patch) = change_json(Change {
        path_abs: &target.to_string_lossy(),
        display: &file,
        kind: change_name(&before, &after),
        old: before.as_deref(),
        new: after.as_deref(),
    });
    let summary = format!("Propose memory edit to {file}");
    let diff = artifact_json(ArtifactInput {
        artifact_id: input.proposal_id,
        run_id: &input.request.run_id,
        bot_id: input.bot_id,
        created_at: input.now,
        summary: &summary,
        files: &[json],
        patch: &patch,
    });
    Ok(edit_prepared(
        &input,
        ProposalKind::MemoryEdit,
        None,
        file.clone(),
        target.to_string_lossy().to_string(),
        summary,
        patch,
        diff,
        edit_data(None, Some(file), &before, &after, false),
    ))
}

fn memory_target_file(input: &BuildInput<'_>) -> Result<String, ProposalError> {
    match &input.request.memory_file {
        Some(file) => validate_memory_file(file),
        None => {
            crate::bots::config::validate_bot_id(input.bot_id).map_err(invalid)?;
            Ok(memory::relative_bot_file(input.bot_id))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn edit_prepared(
    input: &BuildInput<'_>,
    kind: ProposalKind,
    skill_id: Option<String>,
    target: String,
    target_abs: String,
    summary: String,
    patch: String,
    diff: Json,
    edit: EditData,
) -> Prepared {
    Prepared {
        proposal_id: input.proposal_id.to_string(),
        run_id: input.request.run_id.clone(),
        bot_id: input.bot_id.to_string(),
        run_type: input.run_type,
        origin: input.request.origin,
        kind,
        skill_id,
        target,
        target_abs,
        summary,
        render: patch,
        diff,
        files: Vec::new(),
        edit: Some(edit),
    }
}

fn edit_data(
    path: Option<String>,
    file: Option<String>,
    before: &Option<String>,
    after: &Option<String>,
    delete: bool,
) -> EditData {
    EditData {
        path,
        file,
        change: change_name(before, after).to_string(),
        before: before.clone(),
        after: after.clone(),
        old_sha256: before.as_ref().map(|text| sha256_hex(text.as_bytes())),
        new_sha256: after.as_ref().map(|text| sha256_hex(text.as_bytes())),
        delete,
    }
}

fn change_name(before: &Option<String>, after: &Option<String>) -> &'static str {
    match (before, after) {
        (None, Some(_)) => "created",
        (Some(_), None) => "deleted",
        _ => "modified",
    }
}

fn rebuild_pairs(skill: &Skill, relative: &str, after: Option<&str>) -> Vec<(String, String)> {
    let mut map = BTreeMap::new();
    for file in &skill.files {
        if file.path == relative {
            continue;
        }
        if let Ok(bytes) = skills::read_skill_bytes(skill, &file.path)
            && let Ok(text) = String::from_utf8(bytes)
        {
            map.insert(file.path.clone(), text);
        }
    }
    if let Some(after) = after {
        map.insert(relative.to_string(), after.to_string());
    }
    map.into_iter().collect()
}

pub(super) fn read_existing_text(path: &Path) -> Result<Option<String>, ProposalError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(invalid(format!("cannot inspect target: {error}"))),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(invalid("the target must be a regular file"));
    }
    let bytes =
        std::fs::read(path).map_err(|error| invalid(format!("cannot read target: {error}")))?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| invalid("the target file is not UTF-8 text"))
}

pub(super) fn validate_memory_file(file: &str) -> Result<String, ProposalError> {
    memory::validate_relative_file(file).map_err(invalid)?;
    Ok(file.to_string())
}

fn invalid(message: impl Into<String>) -> ProposalError {
    ProposalError::new("invalid_proposal", message)
}
