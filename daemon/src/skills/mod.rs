//! SKILL.md folders: loader, full-contents view, first-use gate, skills layer
//! and script execution as policy-gated tool proposals.

pub mod draft;
pub mod gate;
pub mod layer;
pub mod loader;
pub mod model;
mod parse;
pub mod runner;

use std::path::{Path, PathBuf};

pub use draft::{validate_draft, validate_draft_path};
pub use gate::{GateStatus, pass_gate, record_refusal};
pub use layer::{available_skills, layer_for_bot};
pub use loader::{load_skill, load_skills};
pub use model::{Skill, SkillFile, SkillScript};
pub use runner::invoke_script;

/// The tool names a SKILL.md declares in its front matter.
pub fn declared_tools(text: &str) -> Result<Vec<String>, String> {
    parse::parse_skill_md(text).map(|(front, _)| front.allowed_tools)
}

pub fn skills_dir(app_data: &Path) -> PathBuf {
    app_data.join("skills")
}

pub fn skill_dir(app_data: &Path, skill_id: &str) -> PathBuf {
    skills_dir(app_data).join(skill_id)
}

pub fn validate_skill_id(skill_id: &str) -> Result<(), String> {
    validate_name(skill_id, "skill id")
}

pub fn validate_script_name(name: &str) -> Result<(), String> {
    validate_name(name, "script name")
}

fn validate_name(value: &str, label: &str) -> Result<(), String> {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return Err(format!("{label} must not be empty"));
    };
    if !first.is_ascii_alphanumeric() {
        return Err(format!("{label} {value} must start with a letter or digit"));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(format!(
            "{label} {value} may contain only letters, digits, '_' and '-'"
        ));
    }
    Ok(())
}
