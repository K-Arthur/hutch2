use std::path::Path;

use crate::json::Json;
use crate::sha256::sha256_hex;
use crate::skills::{self, validate_draft};

use super::diff::{ArtifactInput, Change, artifact_json, change_json, render_full_contents};
use super::draft_edit::{build_memory_edit, build_skill_edit};
use super::error::ProposalError;
use super::request::{Demonstration, FileInput, ParsedRequest, ProposalKind, ProposalOrigin};
use super::run_type::RunType;

#[derive(Clone, Debug)]
pub struct StoredFile {
    pub path: String,
    pub content: String,
    pub sha256: String,
}

#[derive(Clone, Debug)]
pub struct EditData {
    pub path: Option<String>,
    pub file: Option<String>,
    pub change: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub old_sha256: Option<String>,
    pub new_sha256: Option<String>,
    pub delete: bool,
}

#[derive(Clone, Debug)]
pub struct Prepared {
    pub proposal_id: String,
    pub run_id: String,
    pub bot_id: String,
    pub run_type: RunType,
    pub origin: ProposalOrigin,
    pub kind: ProposalKind,
    pub skill_id: Option<String>,
    pub target: String,
    pub target_abs: String,
    pub summary: String,
    pub render: String,
    pub diff: Json,
    pub files: Vec<StoredFile>,
    pub edit: Option<EditData>,
}

pub struct BuildInput<'a> {
    pub proposal_id: &'a str,
    pub request: &'a ParsedRequest,
    pub bot_id: &'a str,
    pub app_data: &'a Path,
    pub run_type: RunType,
    pub now: &'a str,
}

pub fn build(input: BuildInput<'_>) -> Result<Prepared, ProposalError> {
    match input.request.kind {
        ProposalKind::NewSkill => build_new_skill(input),
        ProposalKind::SkillEdit => build_skill_edit(input),
        ProposalKind::MemoryEdit => build_memory_edit(input),
    }
}

fn build_new_skill(input: BuildInput<'_>) -> Result<Prepared, ProposalError> {
    let request = input.request;
    let skill_id = request.skill_id.clone().unwrap_or_default();
    skills::validate_skill_id(&skill_id).map_err(invalid)?;
    let destination = ensure_new_skill_absent(input.app_data, &skill_id)?;
    let files = new_skill_files(&skill_id, request)?;
    let pairs: Vec<(String, String)> = files
        .iter()
        .map(|file| (file.path.clone(), file.content.clone()))
        .collect();
    validate_draft(&skill_id, &pairs)
        .map_err(|error| ProposalError::new("invalid_draft", error))?;
    let (stored, diff_files, patch) = new_skill_diff(&destination, &skill_id, &files);
    let summary = format!("Propose new skill {skill_id}");
    let render = render_full_contents(&skill_id, &pairs);
    let diff = artifact_json(ArtifactInput {
        artifact_id: input.proposal_id,
        run_id: &input.request.run_id,
        bot_id: input.bot_id,
        created_at: input.now,
        summary: &summary,
        files: &diff_files,
        patch: &patch,
    });
    Ok(Prepared {
        proposal_id: input.proposal_id.to_string(),
        run_id: input.request.run_id.clone(),
        bot_id: input.bot_id.to_string(),
        run_type: input.run_type,
        origin: request.origin,
        kind: ProposalKind::NewSkill,
        skill_id: Some(skill_id.clone()),
        target: format!("skills/{skill_id}"),
        target_abs: destination.to_string_lossy().to_string(),
        summary,
        render,
        diff,
        files: stored,
        edit: None,
    })
}

fn ensure_new_skill_absent(
    app_data: &Path,
    skill_id: &str,
) -> Result<std::path::PathBuf, ProposalError> {
    let destination = skills::skill_dir(app_data, skill_id);
    if destination.symlink_metadata().is_ok() {
        return Err(ProposalError::new(
            "skill_exists",
            format!("skill {skill_id} already exists; propose an edit instead"),
        ));
    }
    Ok(destination)
}

fn new_skill_files(
    skill_id: &str,
    request: &ParsedRequest,
) -> Result<Vec<FileInput>, ProposalError> {
    let mut files = request.files.clone();
    if let Some(demo) = &request.demonstration
        && !files.iter().any(|file| file.path == "SKILL.md")
    {
        files.push(FileInput {
            path: "SKILL.md".to_string(),
            content: demonstration_skill_md(&request.run_id, demo),
        });
    }
    if files.is_empty() {
        return Err(invalid(format!("skill {skill_id} draft has no files")));
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(files)
}

fn new_skill_diff(
    destination: &Path,
    skill_id: &str,
    files: &[FileInput],
) -> (Vec<StoredFile>, Vec<Json>, String) {
    let mut stored = Vec::new();
    let mut diff_files = Vec::new();
    let mut patch = String::new();
    for file in files {
        let absolute = destination.join(&file.path);
        let display = format!("skills/{skill_id}/{}", file.path);
        let (json, text) = change_json(Change {
            path_abs: &absolute.to_string_lossy(),
            display: &display,
            kind: "created",
            old: None,
            new: Some(&file.content),
        });
        patch.push_str(&text);
        diff_files.push(json);
        stored.push(StoredFile {
            path: file.path.clone(),
            content: file.content.clone(),
            sha256: sha256_hex(file.content.as_bytes()),
        });
    }
    (stored, diff_files, patch)
}

fn demonstration_skill_md(run_id: &str, demo: &Demonstration) -> String {
    let name = sanitize(&demo.name);
    let description = demo
        .description
        .as_deref()
        .map(sanitize)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| format!("Skill learned from a demonstration: {name}"));
    let mut text = format!(
        "---\nname: {name}\ndescription: {description}\n---\n\n# {name}\n\nLearned by showing this flow once on run `{run_id}`.\n\n## Steps\n\n"
    );
    for (index, step) in demo.steps.iter().enumerate() {
        text.push_str(&format!("{}. {}\n", index + 1, sanitize(step)));
    }
    text
}

fn sanitize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn invalid(message: impl Into<String>) -> ProposalError {
    ProposalError::new("invalid_proposal", message)
}
