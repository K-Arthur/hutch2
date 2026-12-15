use std::path::Path;

use crate::store::Store;

use super::gate::gate_status;
use super::loader::load_skills;
use super::model::Skill;

pub fn available_skills(
    app_data: &Path,
    store: &Store,
    bot_id: &str,
) -> Result<Vec<Skill>, String> {
    let bot = crate::bots::config::load_optional(app_data, bot_id)
        .map_err(|error| format!("bot config: {error}"))?;
    let Some(bot) = bot else {
        return Ok(Vec::new());
    };
    let skills = load_skills(app_data)?;
    let mut available = Vec::new();
    for skill in skills {
        if !bot_has_skill(&bot.tools, &skill.id) {
            continue;
        }
        if !gate_status(store, &skill)?.passed {
            continue;
        }
        available.push(skill);
    }
    Ok(available)
}

pub fn layer_for_bot(app_data: &Path, store: &Store, bot_id: &str) -> Result<String, String> {
    let skills = available_skills(app_data, store, bot_id)?;
    let sections: Vec<String> = skills.iter().map(section).collect();
    Ok(sections.join("\n\n"))
}

fn section(skill: &Skill) -> String {
    let mut text = format!("## Skill: {} ({})\n", skill.name, skill.id);
    if let Some(description) = &skill.description {
        text.push_str(description);
        text.push('\n');
    }
    text.push('\n');
    text.push_str(skill.instructions.trim());
    text
}

pub fn bot_has_skill(tools: &[String], skill_id: &str) -> bool {
    let prefix = format!("skill.{skill_id}.");
    tools
        .iter()
        .any(|tool| tool == &format!("skill.{skill_id}") || tool.starts_with(&prefix))
}
