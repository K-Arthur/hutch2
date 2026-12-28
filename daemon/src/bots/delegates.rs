//! Which agents an agent may delegate to, and the rule that a delegate is
//! never wider than the agent handing it the work.
//!
//! "Wider" means the delegate could use a tool the delegating agent cannot.
//! ZeroClaw runs a delegate in bounded mode, capped by the caller's own tools
//! and workspace, so the delegate's own list matters for what it was set up
//! to do; Hutch still refuses a wider one here and again when the delegate
//! tool is called, so a later edit to either agent cannot widen a hand-off.

use std::path::Path;

use crate::json::Json;

use super::config::{BotConfig, BotError, load_optional, validate_bot_id};
use super::lifecycle;

/// Agents one agent may delegate to. Empty means it cannot delegate.
pub const MAX_DELEGATES: usize = 3;

/// Refuses delegates that do not exist, are archived, or are wider than the
/// agent that lists them.
pub fn check(app_data: &Path, config: &BotConfig) -> Result<(), BotError> {
    for id in &config.delegates {
        let delegate = load_optional(app_data, id)
            .map_err(BotError::invalid)?
            .ok_or_else(|| BotError::new("unknown_delegate", format!("unknown agent {id}")))?;
        if lifecycle::is_archived(app_data, id).map_err(BotError::invalid)? {
            return Err(BotError::new(
                "delegate_archived",
                format!("agent {id} is archived"),
            ));
        }
        if let Some(tool) = wider_tool(config, &delegate) {
            return Err(BotError::new(
                "delegate_wider",
                format!(
                    "agent {id} can use {tool}, which {} cannot; a delegate is never wider than the agent handing it work",
                    config.id
                ),
            ));
        }
    }
    Ok(())
}

/// The first tool the delegate has and the parent lacks.
pub fn wider_tool<'a>(parent: &BotConfig, delegate: &'a BotConfig) -> Option<&'a str> {
    delegate
        .tools
        .iter()
        .find(|tool| !parent.tools.contains(tool))
        .map(String::as_str)
}

pub(crate) fn validate(config: &BotConfig) -> Result<(), String> {
    if config.delegates.len() > MAX_DELEGATES {
        return Err(format!(
            "bot {} may delegate to at most {MAX_DELEGATES} agents",
            config.id
        ));
    }
    if config.delegates.len() != {
        let mut ids = config.delegates.clone();
        ids.sort();
        ids.dedup();
        ids.len()
    } {
        return Err(format!("bot {} lists a delegate twice", config.id));
    }
    for delegate in &config.delegates {
        validate_bot_id(delegate)?;
        if delegate == &config.id {
            return Err(format!("bot {} cannot delegate to itself", config.id));
        }
    }
    Ok(())
}

/// The `delegates` list of a config file; absent is empty.
pub(crate) fn parse_list(value: Option<&Json>) -> Result<Vec<String>, String> {
    let key = "delegates";
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| format!("bot config: {key} must be an array"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("bot config: {key} items must be strings"))
        })
        .collect()
}
