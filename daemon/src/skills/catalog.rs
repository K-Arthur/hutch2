//! Progressive-disclosure skill catalog.
//!
//! The prompt layer receives only compact, deterministic summaries (id, name,
//! description, triggers, required MCPs, capabilities) capped to 20 entries and
//! 4 KiB. Full instructions are loaded on demand by `activation`.

use std::path::Path;

use crate::json::Json;
use crate::store::Store;

use super::gate::{GateStatus, gate_status};
use super::layer::bot_has_skill;
use super::loader::{load_skills, load_skills_with};
use super::model::Skill;

pub const MAX_CATALOG_ENTRIES: usize = 20;
pub const MAX_CATALOG_BYTES: usize = 4096;
const MAX_DESCRIPTION_CHARS: usize = 160;
const MAX_WHEN_CHARS: usize = 120;

/// Every discovered skill with its gate state. Malformed or oversized folders
/// are rejected by the loader, never partially loaded.
pub fn catalog(app_data: &Path, store: &Store) -> Result<Vec<(Skill, GateStatus)>, String> {
    catalog_with(app_data, store, None, None)
}

pub fn catalog_with(
    app_data: &Path,
    store: &Store,
    workspace_root: Option<&Path>,
    home: Option<&Path>,
) -> Result<Vec<(Skill, GateStatus)>, String> {
    let skills = load_skills_with(app_data, workspace_root, home)?;
    let mut entries = Vec::with_capacity(skills.len());
    for skill in skills {
        let status = gate_status(store, &skill)?;
        entries.push((skill, status));
    }
    Ok(entries)
}

/// Skills a bot may see in its stable catalog: enabled, granted with
/// `skill.<id>` (or `skill.<id>.<script>`) and passed the first-use gate.
pub fn catalog_for_bot(
    app_data: &Path,
    store: &Store,
    bot_id: &str,
) -> Result<Vec<(Skill, GateStatus)>, String> {
    let bot = crate::bots::config::load_optional(app_data, bot_id)
        .map_err(|error| format!("bot config: {error}"))?;
    let Some(bot) = bot else {
        return Ok(Vec::new());
    };
    let skills = load_skills(app_data)?;
    let mut available = Vec::new();
    for skill in skills {
        if !skill.enabled || !bot_has_skill(&bot.tools, &skill.id) {
            continue;
        }
        let status = gate_status(store, &skill)?;
        if !status.passed {
            continue;
        }
        available.push((skill, status));
    }
    Ok(available)
}

/// The daemon catalog JSON (`GET /v1/skills`): compact summaries with metadata,
/// source, enable state and gate state, never the instruction body.
pub fn catalog_json(app_data: &Path, store: &Store) -> Result<Json, String> {
    let entries = catalog(app_data, store)?;
    Ok(Json::Array(
        entries
            .iter()
            .map(|(skill, gate)| skill.summary_json(gate))
            .collect(),
    ))
}

/// Render the compact stable prompt catalog. Sorted by id, bounded to
/// `MAX_CATALOG_ENTRIES` and `MAX_CATALOG_BYTES` without truncating a line.
pub fn prompt_catalog(entries: &[(Skill, GateStatus)]) -> String {
    let mut sorted: Vec<&Skill> = entries.iter().map(|(skill, _)| skill).collect();
    sorted.sort_by(|left, right| left.id.cmp(&right.id));
    let mut lines = Vec::new();
    let mut bytes = 0usize;
    for skill in sorted.into_iter().take(MAX_CATALOG_ENTRIES) {
        let line = summary_line(skill);
        if bytes + line.len() + 1 > MAX_CATALOG_BYTES {
            break;
        }
        bytes += line.len() + 1;
        lines.push(line);
    }
    lines.join("\n")
}

fn summary_line(skill: &Skill) -> String {
    let mut line = format!("- {}: ", skill.id);
    if skill.name != skill.id {
        line.push_str(&skill.name);
        line.push_str(" — ");
    }
    let description = skill.description.as_deref().unwrap_or("no description");
    line.push_str(&truncate_chars(description, MAX_DESCRIPTION_CHARS));
    if let Some(when) = &skill.when_to_use {
        line.push_str(" | when: ");
        line.push_str(&truncate_chars(when, MAX_WHEN_CHARS));
    }
    if !skill.triggers.is_empty() {
        line.push_str(" | triggers: ");
        line.push_str(&skill.triggers.join(","));
    }
    if !skill.required_mcps.is_empty() {
        line.push_str(" | mcps: ");
        line.push_str(&skill.required_mcps.join(","));
    }
    if !skill.preferred_capabilities.is_empty() {
        line.push_str(" | capabilities: ");
        line.push_str(&skill.preferred_capabilities.join(","));
    }
    line
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}
