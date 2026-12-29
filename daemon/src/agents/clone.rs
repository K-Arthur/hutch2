//! Cloning an agent: the spec is copied under a new id, never its memory,
//! memory grants or workspace.
//!
//! The clone gets an empty memory file, an empty `shared_with`, its own
//! workspace folder (a new one under app data unless the request names one)
//! and the source's model choice. A clone with a schedule or triggers starts
//! paused, so copying an agent never doubles its scheduled work unasked.

use std::path::{Path, PathBuf};

use crate::bots::config::schedule_json;
use crate::bots::config::{
    self, BotConfig, BotError, Schedule, allowed_domains_json, reject_unknown, validate_bot_id,
};
use crate::bots::origin::Origin;
use crate::bots::{memory, pause, triggers};
use crate::json::Json;

pub fn clone_from_json(app_data: &Path, source_id: &str, body: &Json) -> Result<Json, BotError> {
    let object = body
        .as_object()
        .ok_or_else(|| BotError::invalid("the body must be an object"))?;
    reject_unknown(object, &["id", "name", "workspace"]).map_err(BotError::invalid)?;
    let new_id = string(body, "id")?.ok_or_else(|| BotError::invalid("id is required"))?;
    validate_bot_id(&new_id).map_err(BotError::invalid)?;
    let source = config::load_optional(app_data, source_id)
        .map_err(BotError::invalid)?
        .ok_or_else(|| BotError::new("unknown_bot", format!("unknown agent {source_id}")))?;
    if config::bot_path(app_data, &new_id).exists() {
        return Err(BotError::new(
            "bot_exists",
            format!("agent {new_id} already exists"),
        ));
    }
    if memory::bot_memory_path(app_data, &new_id).exists() {
        return Err(BotError::new(
            "memory_exists",
            format!("a memory file for {new_id} already exists; a clone must start empty"),
        ));
    }
    let workspace = match string(body, "workspace")? {
        Some(workspace) => workspace,
        None => new_workspace(app_data, &new_id)?,
    };
    let name = string(body, "name")?.unwrap_or_else(|| format!("{} copy", source.name));
    let create = create_body(app_data, &source, &new_id, &name, &workspace)?;
    crate::bots::create_from_json(app_data, &create)?;
    finish(app_data, &new_id, source_id, &source)?;
    super::view(app_data, &new_id, None)
}

/// Records the clone's origin and pauses it if it would start work on its own.
fn finish(
    app_data: &Path,
    new_id: &str,
    source_id: &str,
    source: &BotConfig,
) -> Result<(), BotError> {
    let internal = |message: String| BotError::new("internal_error", message);
    let mut config = config::load_optional(app_data, new_id)
        .map_err(internal)?
        .ok_or_else(|| internal(format!("clone {new_id} was not saved")))?;
    config.origin = Origin::clone_of(source_id);
    config::save(app_data, &config).map_err(internal)?;
    let starts_work = source.schedule != Schedule::Manual || !source.triggers.is_empty();
    if starts_work {
        pause::set(app_data, new_id, true, &crate::time::now_rfc3339()).map_err(internal)?;
    }
    Ok(())
}

fn create_body(
    app_data: &Path,
    source: &BotConfig,
    new_id: &str,
    name: &str,
    workspace: &str,
) -> Result<Json, BotError> {
    let mut fields = vec![
        ("id", Json::string(new_id)),
        ("name", Json::string(name)),
        ("face", Json::string(&source.face)),
        ("job_description", Json::string(&source.job_description)),
        ("persona", Json::string(&source.persona)),
        (
            "tools",
            Json::Array(source.tools.iter().map(Json::string).collect()),
        ),
        ("workspace", Json::string(workspace)),
        ("schedule", schedule_json(&source.schedule)),
        ("triggers", triggers::list_json(&source.triggers)),
        (
            "memory",
            Json::object(vec![("shared_with", Json::Array(Vec::new()))]),
        ),
        (
            "allowed_domains",
            allowed_domains_json(&source.allowed_domains),
        ),
    ];
    if let Some(model) =
        crate::bots::router_model(app_data, &source.id).map_err(BotError::invalid)?
    {
        fields.push(("model", model));
    }
    Ok(Json::object(fields))
}

/// `<app-data>/agent-workspaces/<id>`, created empty. It must not exist yet,
/// so a clone never lands in a folder another agent already uses.
pub fn new_workspace(app_data: &Path, new_id: &str) -> Result<String, BotError> {
    let path: PathBuf = app_data.join("agent-workspaces").join(new_id);
    if path.exists() {
        return Err(BotError::new(
            "workspace_exists",
            format!(
                "{} already exists; name a workspace for the clone",
                path.display()
            ),
        ));
    }
    std::fs::create_dir_all(&path).map_err(|error| {
        BotError::new(
            "internal_error",
            format!("cannot create {}: {error}", path.display()),
        )
    })?;
    Ok(path.to_string_lossy().into_owned())
}

fn string(body: &Json, key: &str) -> Result<Option<String>, BotError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) if !text.trim().is_empty() => Ok(Some(text.clone())),
        Some(_) => Err(BotError::invalid(format!(
            "{key} must be a non-empty string"
        ))),
    }
}
