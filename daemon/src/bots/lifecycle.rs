//! Agent lifecycle: active or archived.
//!
//! Like the pause flag, archiving is runtime state, not configuration, so it
//! lives in `<app-data>/bot-state/<id>.archived.json` and the agent's config,
//! memory file and transcript history stay untouched. An archived agent is not
//! rendered into ZeroClaw's config, cannot start a run, and loses its proxy
//! token the moment it is archived, so a turn already in flight cannot make
//! another model call. Unarchiving removes the marker.
//!
//! A marker that exists but cannot be read is an error, never "active": the
//! caller must not start work for an agent the user may have archived.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;

use super::config::{MAIN_BOT_ID, reject_unknown, validate_bot_id};
use super::pause::state_dir;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Active,
    Archived,
}

impl AgentState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "active" => Ok(Self::Active),
            "archived" => Ok(Self::Archived),
            other => Err(format!("state must be active or archived, got {other}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lifecycle {
    pub state: AgentState,
    pub archived_at: Option<String>,
}

fn marker_path(app_data: &Path, bot_id: &str) -> Result<PathBuf, String> {
    validate_bot_id(bot_id)?;
    Ok(state_dir(app_data).join(format!("{bot_id}.archived.json")))
}

pub fn read(app_data: &Path, bot_id: &str) -> Result<Lifecycle, String> {
    let path = marker_path(app_data, bot_id)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Lifecycle {
                state: AgentState::Active,
                archived_at: None,
            });
        }
        Err(error) => return Err(format!("cannot read archive state of {bot_id}: {error}")),
    };
    let value = json::parse(&text)
        .map_err(|error| format!("archive state of {bot_id} is not valid JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| format!("archive state of {bot_id} must be an object"))?;
    reject_unknown(object, &["archived_at"])
        .map_err(|error| format!("archive state of {bot_id}: {error}"))?;
    let archived_at = value
        .get("archived_at")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("archive state of {bot_id} is missing archived_at"))?;
    Ok(Lifecycle {
        state: AgentState::Archived,
        archived_at: Some(archived_at.to_string()),
    })
}

pub fn is_archived(app_data: &Path, bot_id: &str) -> Result<bool, String> {
    Ok(read(app_data, bot_id)?.state == AgentState::Archived)
}

/// Archives or restores an agent. The main agent cannot be archived.
/// Archiving an archived agent keeps its original time.
pub fn set(
    app_data: &Path,
    bot_id: &str,
    state: AgentState,
    now: &str,
) -> Result<Lifecycle, String> {
    let path = marker_path(app_data, bot_id)?;
    match state {
        AgentState::Archived if bot_id == MAIN_BOT_ID => {
            Err("the main agent cannot be archived".to_string())
        }
        AgentState::Archived => {
            if let Ok(existing) = read(app_data, bot_id)
                && existing.state == AgentState::Archived
            {
                return Ok(existing);
            }
            let body = Json::object(vec![("archived_at", Json::string(now))]);
            paths::write_atomic(&path, &format!("{body}\n"))
                .map_err(|error| format!("cannot archive {bot_id}: {error}"))?;
            Ok(Lifecycle {
                state,
                archived_at: Some(now.to_string()),
            })
        }
        AgentState::Active => {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("cannot restore {bot_id}: {error}")),
            }
            Ok(Lifecycle {
                state,
                archived_at: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_app_data(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hutch-lifecycle-{name}-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    #[test]
    fn archive_round_trip_keeps_the_first_time() {
        let app_data = temp_app_data("round");
        assert_eq!(
            read(&app_data, "mail").expect("read").state,
            AgentState::Active
        );
        let first = set(
            &app_data,
            "mail",
            AgentState::Archived,
            "2026-12-27T10:00:00Z",
        )
        .expect("archive");
        let again = set(
            &app_data,
            "mail",
            AgentState::Archived,
            "2026-12-27T11:00:00Z",
        )
        .expect("again");
        assert_eq!(first.archived_at, again.archived_at);
        assert!(is_archived(&app_data, "mail").expect("archived"));
        set(
            &app_data,
            "mail",
            AgentState::Active,
            "2026-12-27T12:00:00Z",
        )
        .expect("restore");
        assert!(!is_archived(&app_data, "mail").expect("restored"));
    }

    #[test]
    fn the_main_agent_cannot_be_archived() {
        let app_data = temp_app_data("main");
        let error = set(&app_data, MAIN_BOT_ID, AgentState::Archived, "now").expect_err("main");
        assert!(error.contains("main agent"), "{error}");
    }

    #[test]
    fn an_unreadable_marker_is_an_error_not_active() {
        let app_data = temp_app_data("bad");
        std::fs::create_dir_all(state_dir(&app_data)).expect("state dir");
        std::fs::write(state_dir(&app_data).join("mail.archived.json"), "{").expect("bad");
        assert!(is_archived(&app_data, "mail").is_err());
    }
}
