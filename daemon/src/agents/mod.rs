//! Agents: Hutch's executable identities, one ZeroClaw agent each.
//!
//! An agent is what the daemon has called a bot: the same config files under
//! `bots/`, the same memory files and router model choice. This module adds
//! what the agents API needs on top: the lifecycle state (active or
//! archived), where the agent came from, cloning and templates. It holds no
//! run or session state; the supervisor owns that.

mod clone;

use std::path::Path;

use crate::bots::config::{self, BotError, MAIN_BOT_ID};
use crate::bots::lifecycle::{self, AgentState, Lifecycle};
use crate::bots::origin::Origin;
use crate::json::Json;
use crate::provider::RouterConfig;

pub use clone::{clone_from_json, new_workspace};

/// The agent view: the bot view plus lifecycle state, origin and the agents
/// it may delegate to.
pub fn view(
    app_data: &Path,
    agent_id: &str,
    router: Option<&RouterConfig>,
) -> Result<Json, BotError> {
    let base = crate::bots::get_view_cached(app_data, agent_id, router)?;
    let lifecycle = lifecycle::read(app_data, agent_id)
        .map_err(|error| BotError::new("internal_error", error))?;
    let (origin, delegates) =
        match config::load_optional(app_data, agent_id).map_err(BotError::invalid)? {
            Some(config) => (config.origin, config.delegates),
            None => (Origin::user(), Vec::new()),
        };
    let base = with_agent_fields(base, &lifecycle, &origin);
    Ok(append(
        base,
        vec![(
            "delegates",
            Json::Array(delegates.iter().map(Json::string).collect()),
        )],
    ))
}

/// Agents in id order, the main agent first. `state` filters by lifecycle.
pub fn list(
    app_data: &Path,
    router: Option<&RouterConfig>,
    state: Option<AgentState>,
) -> Result<Vec<Json>, BotError> {
    let mut ids: Vec<String> = config::list(app_data)
        .map_err(|error| BotError::new("bot_config_unavailable", error))?
        .into_iter()
        .map(|config| config.id)
        .filter(|id| id != MAIN_BOT_ID)
        .collect();
    ids.sort();
    ids.insert(0, MAIN_BOT_ID.to_string());
    let mut views = Vec::new();
    for id in ids {
        let view = view(app_data, &id, router)?;
        let matches = state
            .is_none_or(|wanted| view.get("state").and_then(Json::as_str) == Some(wanted.as_str()));
        if matches {
            views.push(view);
        }
    }
    Ok(views)
}

/// Archives or restores an agent and returns the new lifecycle. The caller
/// withdraws the agent's proxy token and cancels its live turn.
pub fn set_state(
    app_data: &Path,
    agent_id: &str,
    state: AgentState,
) -> Result<Lifecycle, BotError> {
    if agent_id == MAIN_BOT_ID && state == AgentState::Archived {
        return Err(BotError::new(
            "main_agent_not_archivable",
            "the main agent cannot be archived",
        ));
    }
    if config::load_optional(app_data, agent_id)
        .map_err(BotError::invalid)?
        .is_none()
    {
        return Err(BotError::new(
            "unknown_bot",
            format!("unknown agent {agent_id}"),
        ));
    }
    lifecycle::set(app_data, agent_id, state, &crate::time::now_rfc3339())
        .map_err(|error| BotError::new("internal_error", error))
}

/// Templates an agent can be made from: the ready-made catalog.
pub fn templates(app_data: &Path) -> Json {
    let Json::Array(items) = crate::ready_made::list(app_data) else {
        return Json::Array(Vec::new());
    };
    Json::Array(
        items
            .into_iter()
            .map(|item| append(item, vec![("kind", Json::string("ready_made"))]))
            .collect(),
    )
}

fn with_agent_fields(base: Json, lifecycle: &Lifecycle, origin: &Origin) -> Json {
    append(
        base,
        vec![
            ("state", Json::string(lifecycle.state.as_str())),
            ("archived_at", Json::from(lifecycle.archived_at.clone())),
            ("origin", origin.to_json()),
        ],
    )
}

fn append(value: Json, fields: Vec<(&str, Json)>) -> Json {
    match value {
        Json::Object(mut entries) => {
            for (key, field) in fields {
                entries.retain(|(existing, _)| existing != key);
                entries.push((key.to_string(), field));
            }
            Json::Object(entries)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests;
