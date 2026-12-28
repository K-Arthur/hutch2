//! SKILL.md folders: layered discovery, progressive catalog, on-demand
//! activation/reference reads, first-use gate and policy-gated script tools.

pub mod activation;
pub mod audit;
pub mod browse;
pub mod builtin;
pub mod catalog;
pub mod diff;
pub mod discovery;
pub mod draft;
pub mod frontmatter;
pub mod gate;
pub mod install;
pub mod journal;
pub mod layer;
pub mod limits;
pub mod loader;
pub mod managed;
pub mod managed_ops;
pub mod model;
mod parse;
pub mod review;
pub mod runner;
pub(crate) mod script_exec;
pub mod signers;
pub mod source;

use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::store::Store;

pub use activation::{ActiveSkill, ReferenceRead, SkillSession};
pub use catalog::{catalog, catalog_for_bot, catalog_json, prompt_catalog};
pub use draft::{validate_draft, validate_draft_path};
pub use gate::{GateStatus, pass_gate, record_refusal};
pub use layer::{available_skills, layer_for_bot};
pub use loader::{load_skill, load_skill_with, load_skills, load_skills_with, read_skill_bytes};
pub use model::{Skill, SkillFile, SkillScript, SkillSource};

/// The tool names a SKILL.md declares in its front matter.
pub fn declared_tools(text: &str) -> Result<Vec<String>, String> {
    frontmatter::parse_skill_md(text).map(|(front, _)| front.allowed_tools)
}

pub fn skills_dir(app_data: &Path) -> PathBuf {
    app_data.join("skills")
}

/// The writable app-data skill directory for a skill id (install/apply paths).
pub fn skill_dir(app_data: &Path, skill_id: &str) -> PathBuf {
    skills_dir(app_data).join(skill_id)
}

/// Whether a skill can be resolved from workspace, user, app-data or built-in.
pub fn skill_exists(app_data: &Path, skill_id: &str) -> bool {
    discovery::Discovery::new(app_data).exists(skill_id)
}

/// Enable or disable a discovered skill without deleting its folder.
pub fn set_enabled(app_data: &Path, skill_id: &str, enabled: bool) -> Result<bool, String> {
    if !skill_exists(app_data, skill_id) {
        return Err(format!("unknown skill {skill_id}"));
    }
    discovery::set_enabled(app_data, skill_id, enabled)
}

/// Re-scan and validate every skill, returning the catalog snapshot counts.
pub fn reload(app_data: &Path, store: &Store) -> Result<Json, String> {
    let entries = catalog(app_data, store)?;
    let enabled = entries.iter().filter(|(skill, _)| skill.enabled).count();
    let disabled = entries.len() - enabled;
    let ids: Vec<Json> = entries
        .iter()
        .map(|(skill, _)| Json::string(&skill.id))
        .collect();
    Ok(Json::object(vec![
        ("reloaded", Json::from(true)),
        ("count", Json::from(entries.len())),
        ("enabled", Json::from(enabled)),
        ("disabled", Json::from(disabled)),
        ("skills", Json::Array(ids)),
    ]))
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
