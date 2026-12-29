//! Ready-made assistants: Studio (video editor) and Planner (content planner).
//!
//! Adding one writes its skill folders (never over a skill that already
//! exists) and creates an ordinary bot whose tools are `skill.<id>` only. The
//! first-use gate still decides, per skill, whether the assistant may read it.

mod catalog;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use crate::bots::{self, config::bot_path};
use crate::json::Json;
use crate::setup::bot::stored_workspace;
use crate::skills::{self, gate};
use crate::store::Store;

pub use catalog::{ShippedSkill, Template, template, templates};

#[derive(Debug)]
pub struct ReadyMadeError {
    pub code: &'static str,
    pub message: String,
}

impl ReadyMadeError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

pub fn list(app_data: &Path) -> Json {
    let items = templates()
        .into_iter()
        .map(|template| {
            let skills = template
                .skills
                .iter()
                .map(|skill| {
                    Json::object(vec![
                        ("id", Json::string(skill.id)),
                        ("title", Json::string(skill.title)),
                        (
                            "installed",
                            Json::from(skills::skill_dir(app_data, skill.id).is_dir()),
                        ),
                    ])
                })
                .collect();
            Json::object(vec![
                ("id", Json::string(template.id)),
                ("name", Json::string(template.name)),
                ("face", Json::string(template.face)),
                ("summary", Json::string(template.summary)),
                ("version", Json::string(template.version)),
                (
                    "added",
                    Json::from(bot_path(app_data, template.id).is_file()),
                ),
                ("skills", Json::Array(skills)),
            ])
        })
        .collect();
    Json::Array(items)
}

pub fn add(app_data: &Path, store: &Store, id: &str) -> Result<Json, ReadyMadeError> {
    let template = template(id).ok_or_else(|| {
        ReadyMadeError::new(
            "unknown_ready_made",
            format!("no ready-made assistant {id}"),
        )
    })?;
    if bot_path(app_data, template.id).exists() {
        return Err(ReadyMadeError::new(
            "ready_made_exists",
            format!("{} is already added", template.name),
        ));
    }
    let workspace = stored_workspace(app_data)
        .map_err(|error| ReadyMadeError::new("workspace_not_set", error.message))?;
    let grants = bridge_grants(template)?;
    let written = install_skills(app_data, template)?;
    if let Err(error) = bots::create_from_json(app_data, &bot_body(template, &workspace, &grants)) {
        remove_all(&written);
        return Err(ReadyMadeError::new(error.code, error.message));
    }
    record_origin(app_data, template)?;
    let skills = skill_views(app_data, store, template)?;
    Ok(Json::object(vec![
        ("bot_id", Json::string(template.id)),
        ("name", Json::string(template.name)),
        ("skills", Json::Array(skills)),
    ]))
}

/// Marks the new agent as made from this template version.
fn record_origin(app_data: &Path, template: &Template) -> Result<(), ReadyMadeError> {
    let fail = |message: String| ReadyMadeError::new("ready_made_write_failed", message);
    let mut config = bots::config::load_optional(app_data, template.id)
        .map_err(fail)?
        .ok_or_else(|| fail(format!("{} was not saved", template.name)))?;
    config.origin = bots::origin::Origin::template(template.id, template.version);
    bots::config::save(app_data, &config).map_err(fail)
}

fn install_skills(app_data: &Path, template: &Template) -> Result<Vec<PathBuf>, ReadyMadeError> {
    for skill in template.skills {
        let files = vec![("SKILL.md".to_string(), skill.text.to_string())];
        skills::validate_draft(skill.id, &files)
            .map_err(|error| ReadyMadeError::new("ready_made_invalid", error))?;
    }
    let mut written = Vec::new();
    for skill in template.skills {
        let dir = skills::skill_dir(app_data, skill.id);
        if dir.symlink_metadata().is_ok() {
            continue;
        }
        if let Err(error) = write_skill(&dir, skill) {
            remove_all(&written);
            return Err(error);
        }
        written.push(dir);
    }
    Ok(written)
}

fn write_skill(dir: &Path, skill: &ShippedSkill) -> Result<(), ReadyMadeError> {
    let io =
        |error: std::io::Error| ReadyMadeError::new("ready_made_write_failed", error.to_string());
    std::fs::create_dir_all(dir).map_err(io)?;
    let files =
        skills::builtin::files_for(skill.id).unwrap_or_else(|| vec![("SKILL.md", skill.text)]);
    for (relative, text) in files {
        let target = dir.join(relative);
        if let Some(parent) = target.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            let _ = std::fs::remove_dir_all(dir);
            return Err(io(error));
        }
        if let Err(error) = std::fs::write(&target, text.as_bytes()) {
            let _ = std::fs::remove_dir_all(dir);
            return Err(io(error));
        }
    }
    Ok(())
}

fn remove_all(dirs: &[PathBuf]) {
    for dir in dirs {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The Hutch tools the shipped skills declare, as the tool-list entries the
/// policy layer checks. Decisions that belong to the person are never granted.
fn bridge_grants(template: &Template) -> Result<Vec<String>, ReadyMadeError> {
    let mut declared = Vec::new();
    for skill in template.skills {
        let tools = skills::declared_tools(skill.text)
            .map_err(|error| ReadyMadeError::new("ready_made_invalid", error))?;
        declared.extend(tools);
    }
    Ok(crate::agent_bridge::grants_for_declared(&declared))
}

fn bot_body(template: &Template, workspace: &Path, grants: &[String]) -> Json {
    let tools = template
        .skills
        .iter()
        .map(|skill| format!("skill.{}", skill.id))
        .chain(grants.iter().cloned())
        .chain(
            crate::agent_bridge::SKILL_TOOL_NAMES
                .iter()
                .map(|name| crate::agent_bridge::action_tool(name)),
        )
        .map(Json::string)
        .collect();
    Json::object(vec![
        ("id", Json::string(template.id)),
        ("name", Json::string(template.name)),
        ("face", Json::string(template.face)),
        ("job_description", Json::string(template.job_description)),
        ("persona", Json::string(template.persona)),
        ("tools", Json::Array(tools)),
        ("workspace", Json::string(workspace.to_string_lossy())),
        (
            "schedule",
            Json::object(vec![("kind", Json::string("manual"))]),
        ),
    ])
}

fn skill_views(
    app_data: &Path,
    store: &Store,
    template: &Template,
) -> Result<Vec<Json>, ReadyMadeError> {
    let fail = |message: String| ReadyMadeError::new("ready_made_read_failed", message);
    let mut views = Vec::new();
    for shipped in template.skills {
        let skill = skills::load_skill(app_data, shipped.id).map_err(fail)?;
        let status = gate::gate_status(store, &skill).map_err(fail)?;
        views.push(Json::object(vec![
            ("id", Json::string(shipped.id)),
            ("title", Json::string(shipped.title)),
            ("digest", Json::string(&skill.digest)),
            ("needs_review", Json::from(!status.passed)),
        ]));
    }
    Ok(views)
}
