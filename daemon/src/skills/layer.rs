use std::path::Path;

use crate::store::Store;

use super::catalog::{catalog_for_bot, prompt_catalog};
use super::model::Skill;

pub fn available_skills(
    app_data: &Path,
    store: &Store,
    bot_id: &str,
) -> Result<Vec<Skill>, String> {
    Ok(catalog_for_bot(app_data, store, bot_id)?
        .into_iter()
        .map(|(skill, _)| skill)
        .collect())
}

/// The stable skills prompt layer: compact catalog summaries only. Full
/// `SKILL.md` bodies are fetched on demand by skill activation, keeping the
/// prefix small and KV-cache friendly.
pub fn layer_for_bot(app_data: &Path, store: &Store, bot_id: &str) -> Result<String, String> {
    let entries = catalog_for_bot(app_data, store, bot_id)?;
    Ok(prompt_catalog(&entries))
}

pub fn bot_has_skill(tools: &[String], skill_id: &str) -> bool {
    let prefix = format!("skill.{skill_id}.");
    tools
        .iter()
        .any(|tool| tool == &format!("skill.{skill_id}") || tool.starts_with(&prefix))
}
