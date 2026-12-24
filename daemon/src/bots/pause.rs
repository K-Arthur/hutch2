//! Per-assistant pause flag.
//!
//! Pausing is runtime state, not configuration, so it lives in
//! `<app-data>/bot-state/<id>.json` and the bot config file and its schema stay
//! untouched. A paused assistant starts nothing on its own: the scheduler and
//! the event triggers record a skipped firing with reason `paused` instead of
//! starting a run. Work the user starts themselves is not affected.
//!
//! A state file that cannot be read is an error, never "not paused": the
//! caller must not start work for an assistant the user may have stopped.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;

use super::config::{reject_unknown, validate_bot_id};

pub const REASON: &str = "paused";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pause {
    pub paused: bool,
    changed_at: Option<String>,
}

impl Pause {
    pub fn active() -> Self {
        Self {
            paused: false,
            changed_at: None,
        }
    }

    /// The state of an assistant whose file cannot be read: held, with no time.
    pub fn unreadable() -> Self {
        Self {
            paused: true,
            changed_at: None,
        }
    }

    /// When the assistant was paused; `None` while it is running.
    pub fn since(&self) -> Option<&str> {
        self.changed_at.as_deref().filter(|_| self.paused)
    }
}

pub fn state_dir(app_data: &Path) -> PathBuf {
    app_data.join("bot-state")
}

fn state_path(app_data: &Path, bot_id: &str) -> Result<PathBuf, String> {
    validate_bot_id(bot_id)?;
    Ok(state_dir(app_data).join(format!("{bot_id}.json")))
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn read(app_data: &Path, bot_id: &str) -> Result<Pause, String> {
    let path = state_path(app_data, bot_id)?;
    if !path.exists() {
        return Ok(Pause::active());
    }
    read_file(&path)
}

/// The state of the named assistants, for building the bot list in one pass.
/// One bad file never hides the others, and files for assistants that do not
/// exist are not read. An assistant whose file cannot be read is reported
/// paused: the scheduler skips it (`pause_state_unreadable`) until the file is
/// repaired, so "running" would be wrong. Pausing or resuming it repairs it.
pub fn read_for(app_data: &Path, ids: &[String]) -> BTreeMap<String, Pause> {
    ids.iter()
        .map(|id| {
            let state = read(app_data, id).unwrap_or_else(|_| Pause::unreadable());
            (id.clone(), state)
        })
        .collect()
}

/// Pauses or resumes. Pausing an assistant that is already paused keeps the
/// original time. An unreadable earlier file is replaced: choosing a state is
/// the user's way to repair it.
pub fn set(app_data: &Path, bot_id: &str, paused: bool, now: &str) -> Result<Pause, String> {
    let path = state_path(app_data, bot_id)?;
    let earlier = if path.exists() {
        read_file(&path).ok()
    } else {
        None
    };
    let changed_at = match earlier {
        Some(state) if state.paused == paused => state.changed_at,
        _ => None,
    }
    .unwrap_or_else(|| now.to_string());
    let next = Pause {
        paused,
        changed_at: Some(changed_at),
    };
    let body = Json::object(vec![
        ("paused", Json::from(next.paused)),
        (
            "changed_at",
            Json::string(next.changed_at.clone().unwrap_or_default()),
        ),
    ]);
    paths::write_atomic(&path, &format!("{body}\n"))
        .map_err(|error| format!("cannot write {}: {error}", file_label(&path)))?;
    Ok(next)
}

fn read_file(path: &Path) -> Result<Pause, String> {
    let label = file_label(path);
    let text = fs::read_to_string(path).map_err(|error| format!("cannot read {label}: {error}"))?;
    let value =
        json::parse(&text).map_err(|error| format!("{label} is not valid JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| format!("{label} must be an object"))?;
    reject_unknown(object, &["paused", "changed_at"])
        .map_err(|error| format!("{label}: {error}"))?;
    let paused = value
        .get("paused")
        .and_then(Json::as_bool)
        .ok_or_else(|| format!("{label} is missing a boolean \"paused\""))?;
    let changed_at = value
        .get("changed_at")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{label} is missing \"changed_at\""))?;
    Ok(Pause {
        paused,
        changed_at: Some(changed_at.to_string()),
    })
}

#[cfg(test)]
#[path = "pause_tests.rs"]
mod tests;
