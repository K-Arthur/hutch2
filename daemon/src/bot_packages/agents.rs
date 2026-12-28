//! Making and updating agents from package templates.
//!
//! An installed agent is `<package id>-<template id>` with a new empty
//! workspace under app data, empty memory, no triggers and the default model.
//! Delegates are set in a second pass, once every agent of the package
//! exists, so each one is checked against the agent it names. An agent with
//! a schedule is added paused.

use std::path::{Path, PathBuf};

use crate::bots::config::{self, BotConfig, Schedule, schedule_json};
use crate::bots::origin::Origin;
use crate::json::Json;

use super::format::{Package, Template};
use super::{PackageError, agent_id};

/// What an install or update made, so a failure can be undone.
#[derive(Default)]
pub(super) struct Made {
    pub agents: Vec<String>,
    pub workspaces: Vec<PathBuf>,
}

impl Made {
    /// Removes what this attempt made. Nothing was recorded for these agents
    /// yet, so the files are all there is.
    pub fn undo(&self, app_data: &Path) {
        for id in &self.agents {
            let _ = std::fs::remove_file(config::bot_path(app_data, id));
            let _ = std::fs::remove_file(
                crate::bots::pause::state_dir(app_data).join(format!("{id}.json")),
            );
        }
        for workspace in &self.workspaces {
            let _ = std::fs::remove_dir(workspace);
        }
    }
}

pub(super) fn create(
    app_data: &Path,
    package: &Package,
    template: &Template,
    made: &mut Made,
) -> Result<String, PackageError> {
    let id = agent_id(&package.manifest.id, &template.template_id);
    let workspace = crate::agents::new_workspace(app_data, &id).map_err(bot_error)?;
    made.workspaces.push(PathBuf::from(&workspace));
    let list = |items: &[String]| Json::Array(items.iter().map(Json::string).collect());
    let body = Json::object(vec![
        ("id", Json::string(&id)),
        ("name", Json::string(&template.name)),
        ("face", Json::string(&template.face)),
        ("job_description", Json::string(&template.job_description)),
        ("persona", Json::string(&template.persona)),
        ("tools", list(&template.tools)),
        ("workspace", Json::string(&workspace)),
        ("schedule", schedule_json(&template.schedule)),
    ]);
    crate::bots::create_from_json(app_data, &body).map_err(bot_error)?;
    made.agents.push(id.clone());
    if template.schedule != Schedule::Manual {
        crate::bots::pause::set(app_data, &id, true, &crate::time::now_rfc3339())
            .map_err(PackageError::internal)?;
    }
    Ok(id)
}

/// Brings an existing agent's spec to the template's: name, face, job,
/// persona, tools and schedule. Its workspace, memory, triggers and model
/// stay as they are. Returns whether anything changed.
pub(super) fn update_spec(
    app_data: &Path,
    id: &str,
    template: &Template,
) -> Result<bool, PackageError> {
    let mut agent = load(app_data, id)?;
    let before = agent.clone();
    let now_scheduled =
        before.schedule == Schedule::Manual && template.schedule != Schedule::Manual;
    agent.name = template.name.clone();
    agent.face = template.face.clone();
    agent.job_description = template.job_description.clone();
    agent.persona = template.persona.clone();
    agent.tools = template.tools.clone();
    agent.schedule = template.schedule.clone();
    agent.delegates = Vec::new();
    config::save(app_data, &agent).map_err(PackageError::internal)?;
    if now_scheduled {
        crate::bots::pause::set(app_data, id, true, &crate::time::now_rfc3339())
            .map_err(PackageError::internal)?;
    }
    Ok(spec_changed(&before, &agent))
}

/// Second pass: origin and delegates for every agent of the package.
pub(super) fn link(app_data: &Path, package: &Package) -> Result<(), PackageError> {
    let manifest = &package.manifest;
    for template in &package.templates {
        let id = agent_id(&manifest.id, &template.template_id);
        let mut agent = load(app_data, &id)?;
        agent.origin = Origin::package(&manifest.id, &manifest.version);
        agent.delegates = template
            .delegates
            .iter()
            .map(|target| agent_id(&manifest.id, target))
            .collect();
        crate::bots::delegates::check(app_data, &agent).map_err(bot_error)?;
        config::save(app_data, &agent).map_err(PackageError::internal)?;
    }
    Ok(())
}

fn spec_changed(before: &BotConfig, after: &BotConfig) -> bool {
    before.name != after.name
        || before.face != after.face
        || before.job_description != after.job_description
        || before.persona != after.persona
        || before.tools != after.tools
        || before.schedule != after.schedule
}

fn load(app_data: &Path, id: &str) -> Result<BotConfig, PackageError> {
    config::load_optional(app_data, id)
        .map_err(PackageError::internal)?
        .ok_or_else(|| PackageError::new(409, "agent_missing", format!("agent {id} is gone")))
}

pub(super) fn bot_error(error: config::BotError) -> PackageError {
    let status = match error.code {
        "bot_exists" | "workspace_exists" | "delegate_archived" | "delegate_wider" => 409,
        "invalid_bot" | "unknown_delegate" => 422,
        _ => 500,
    };
    PackageError::new(status, error.code, error.message)
}
