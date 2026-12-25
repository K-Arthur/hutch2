use std::path::Path;

use crate::bots;
use crate::bots::config::{BotError, MAIN_BOT_ID};
use crate::json::Json;
use crate::provider::{load_config, router_path};

use super::SetupError;
use super::state::policy_workspace;

pub fn create_main_bot(app_data: &Path, name: Option<&str>) -> Result<(Json, bool), SetupError> {
    let existing = bots::config::load_optional(app_data, MAIN_BOT_ID)
        .map_err(|error| SetupError::invalid("invalid_bot", error))?;
    if existing.is_some() {
        let view = bots::get_view(app_data, MAIN_BOT_ID).map_err(map_bot)?;
        return Ok((view, false));
    }
    let workspace = stored_workspace(app_data)?;
    require_router_model(app_data)?;
    let name = name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Hutch");
    let body = Json::object(vec![
        ("id", Json::string(MAIN_BOT_ID)),
        ("name", Json::string(name)),
        ("face", Json::string("hutch")),
        ("job_description", Json::string("Hutch's main assistant")),
        ("persona", Json::string("")),
        ("tools", Json::Array(Vec::new())),
        (
            "workspace",
            Json::string(workspace.to_string_lossy().to_string()),
        ),
        (
            "schedule",
            Json::object(vec![("kind", Json::string("manual"))]),
        ),
        (
            "memory",
            Json::object(vec![("shared_with", Json::Array(Vec::new()))]),
        ),
    ]);
    match bots::create_from_json(app_data, &body) {
        Ok(view) => Ok((view, true)),
        Err(error) if error.code == "bot_exists" => {
            let view = bots::get_view(app_data, MAIN_BOT_ID).map_err(map_bot)?;
            Ok((view, false))
        }
        Err(error) => Err(map_bot(error)),
    }
}

pub(crate) fn stored_workspace(app_data: &Path) -> Result<std::path::PathBuf, SetupError> {
    let workspace = policy_workspace(app_data).ok_or_else(|| {
        SetupError::conflict(
            "workspace_not_set",
            "choose a workspace folder before creating the main bot",
        )
    })?;
    let canonical = std::fs::canonicalize(&workspace).map_err(|error| {
        SetupError::conflict(
            "workspace_not_set",
            format!("workspace {workspace} is not accessible: {error}"),
        )
    })?;
    if !canonical.is_dir() {
        return Err(SetupError::conflict(
            "workspace_not_set",
            format!("workspace {} is not a directory", canonical.display()),
        ));
    }
    Ok(canonical)
}

fn require_router_model(app_data: &Path) -> Result<(), SetupError> {
    if !router_path(app_data).exists() {
        return Err(SetupError::conflict(
            "provider_not_connected",
            "connect a model before creating the main bot",
        ));
    }
    let config = load_config(app_data).map_err(|error| {
        SetupError::conflict(
            "provider_not_connected",
            format!("provider/router configuration is not usable: {error}"),
        )
    })?;
    let Some(choice) = config.router.bots.get(MAIN_BOT_ID) else {
        return Err(SetupError::conflict(
            "provider_not_connected",
            "the router has no default model; connect a model first",
        ));
    };
    if choice.provider.is_none() || choice.model.is_none() {
        return Err(SetupError::conflict(
            "provider_not_connected",
            "the router has no provider/model pinned for the main bot",
        ));
    }
    Ok(())
}

fn map_bot(error: BotError) -> SetupError {
    let status = match error.code {
        "unknown_bot" => 404,
        "bot_exists" | "router_config_unavailable" => 409,
        "internal_error" => 500,
        _ => 400,
    };
    SetupError::new(error.code, status, error.message)
}
