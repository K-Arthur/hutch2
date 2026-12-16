use crate::json::Json;

use super::error::ProposalError;
use super::request_fields::{
    invalid, optional_bool, optional_raw_text, optional_text, parse_demonstration, parse_files,
    reject_present, reject_unknown, required_text, required_text_allow_empty,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalKind {
    NewSkill,
    SkillEdit,
    MemoryEdit,
}

impl ProposalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NewSkill => "new_skill",
            Self::SkillEdit => "skill_edit",
            Self::MemoryEdit => "memory_edit",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "new_skill" => Some(Self::NewSkill),
            "skill_edit" => Some(Self::SkillEdit),
            "memory_edit" => Some(Self::MemoryEdit),
            _ => None,
        }
    }

    pub fn tool(self) -> &'static str {
        match self {
            Self::NewSkill => "proposal.skill.create",
            Self::SkillEdit => "proposal.skill.edit",
            Self::MemoryEdit => "proposal.memory.edit",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalOrigin {
    CompletedTask,
    Demonstration,
}

impl ProposalOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CompletedTask => "completed_task",
            Self::Demonstration => "demonstration",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "completed_task" => Some(Self::CompletedTask),
            "demonstration" => Some(Self::Demonstration),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FileInput {
    pub path: String,
    pub content: String,
}

#[derive(Clone, Debug)]
pub struct Demonstration {
    pub name: String,
    pub description: Option<String>,
    pub steps: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ParsedRequest {
    pub run_id: String,
    pub kind: ProposalKind,
    pub origin: ProposalOrigin,
    pub skill_id: Option<String>,
    pub files: Vec<FileInput>,
    pub skill_path: Option<String>,
    pub delete: bool,
    pub content: Option<String>,
    pub memory_file: Option<String>,
    pub demonstration: Option<Demonstration>,
}

pub(super) const FIELDS: &[&str] = &[
    "run_id",
    "kind",
    "origin",
    "skill_id",
    "files",
    "path",
    "content",
    "delete",
    "file",
    "demonstration",
];

/// Reads only the run id so a private run is refused before any other field
/// is parsed, stored, or sent to the intent checker.
pub fn run_id_only(value: &Json) -> Result<String, ProposalError> {
    let _object = value
        .as_object()
        .ok_or_else(|| invalid("the body must be an object"))?;
    required_text(value, "run_id")
}

pub fn parse(value: &Json) -> Result<ParsedRequest, ProposalError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("the body must be an object"))?;
    reject_unknown(object)?;
    let run_id = required_text(value, "run_id")?;
    let kind = ProposalKind::parse(&required_text(value, "kind")?)
        .ok_or_else(|| invalid("unknown proposal kind"))?;
    let origin = match optional_text(value, "origin")? {
        Some(text) => ProposalOrigin::parse(&text)
            .ok_or_else(|| invalid("origin must be completed_task or demonstration"))?,
        None => ProposalOrigin::CompletedTask,
    };
    match kind {
        ProposalKind::NewSkill => parse_new_skill(value, run_id, origin),
        ProposalKind::SkillEdit => parse_skill_edit(value, run_id, origin),
        ProposalKind::MemoryEdit => parse_memory_edit(value, run_id, origin),
    }
}

fn parse_new_skill(
    value: &Json,
    run_id: String,
    origin: ProposalOrigin,
) -> Result<ParsedRequest, ProposalError> {
    reject_present(value, &["path", "content", "delete", "file"])?;
    let skill_id = Some(required_text(value, "skill_id")?);
    let files = parse_files(value)?;
    let demonstration = parse_demonstration(value)?;
    if demonstration.is_some() && origin != ProposalOrigin::Demonstration {
        return Err(invalid("a demonstration flow needs origin demonstration"));
    }
    if files.is_empty() && demonstration.is_none() {
        return Err(invalid("new_skill needs files or a demonstration"));
    }
    Ok(ParsedRequest {
        run_id,
        kind: ProposalKind::NewSkill,
        origin,
        skill_id,
        files,
        skill_path: None,
        delete: false,
        content: None,
        memory_file: None,
        demonstration,
    })
}

fn parse_skill_edit(
    value: &Json,
    run_id: String,
    origin: ProposalOrigin,
) -> Result<ParsedRequest, ProposalError> {
    reject_present(value, &["files", "file", "demonstration"])?;
    let skill_id = Some(required_text(value, "skill_id")?);
    let skill_path = Some(required_text(value, "path")?);
    let delete = optional_bool(value, "delete")?.unwrap_or(false);
    let content = optional_raw_text(value, "content")?;
    if !delete && content.is_none() {
        return Err(invalid("skill_edit needs content unless delete is true"));
    }
    if delete && content.is_some() {
        return Err(invalid("skill_edit cannot carry content when deleting"));
    }
    Ok(ParsedRequest {
        run_id,
        kind: ProposalKind::SkillEdit,
        origin,
        skill_id,
        files: Vec::new(),
        skill_path,
        delete,
        content,
        memory_file: None,
        demonstration: None,
    })
}

fn parse_memory_edit(
    value: &Json,
    run_id: String,
    origin: ProposalOrigin,
) -> Result<ParsedRequest, ProposalError> {
    reject_present(
        value,
        &["skill_id", "path", "files", "delete", "demonstration"],
    )?;
    let content = Some(required_text_allow_empty(value, "content")?);
    let memory_file = optional_text(value, "file")?;
    Ok(ParsedRequest {
        run_id,
        kind: ProposalKind::MemoryEdit,
        origin,
        skill_id: None,
        files: Vec::new(),
        skill_path: None,
        delete: false,
        content,
        memory_file,
        demonstration: None,
    })
}
