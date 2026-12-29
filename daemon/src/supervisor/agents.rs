//! Per-agent session setup for general runs.
//!
//! Every Hutch agent is its own ZeroClaw agent (`[agents.<id>]`), so a run
//! opens its session with the agent's alias and its workspace as `cwd`, which
//! ZeroClaw uses as the file and shell jail. Before a session opens this module
//! refuses an archived or busy agent and makes sure the running engine renders
//! the agent: an agent created after the engine started is loaded by
//! restarting the engine while no other run is live.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use super::runtime::{Shared, lock, persist_locked, spawn_child_locked};
use super::{PromptTurn, SupervisorError};

const BUSY_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone, Debug)]
pub(crate) struct AgentSession {
    pub alias: String,
    pub cwd: Option<PathBuf>,
}

pub(crate) fn prepare_locked(
    shared: &Arc<Shared>,
    bot_id: &str,
) -> Result<AgentSession, SupervisorError> {
    let app_data = &shared.config.app_data;
    let archived = crate::bots::lifecycle::is_archived(app_data, bot_id).map_err(|message| {
        SupervisorError::Agent {
            code: "agent_state_unreadable",
            message,
        }
    })?;
    if archived {
        return Err(SupervisorError::Agent {
            code: "agent_archived",
            message: format!("agent {bot_id} is archived; restore it to start a run"),
        });
    }
    if let Some(run_id) = wait_not_busy(shared, bot_id) {
        return Err(SupervisorError::Agent {
            code: "agent_busy",
            message: format!("agent {bot_id} is still answering in run {run_id}"),
        });
    }
    let bot = crate::bots::config::load_optional(app_data, bot_id).map_err(|message| {
        SupervisorError::Agent {
            code: "agent_config_invalid",
            message,
        }
    })?;
    if bot.is_none() && bot_id != crate::bots::config::MAIN_BOT_ID {
        return Err(SupervisorError::Agent {
            code: "unknown_bot",
            message: format!("unknown agent {bot_id}"),
        });
    }
    let cwd = workspace(app_data, bot.as_ref())?;
    ensure_rendered(shared, bot_id)?;
    Ok(AgentSession {
        alias: bot_id.to_string(),
        cwd,
    })
}

/// A run's transcript can record its end a moment before the supervisor
/// finishes the run and releases its attribution, so a client that starts the
/// next turn as soon as it sees the end waits briefly instead of being told
/// the agent is busy. Returns the run still holding the agent, if any.
fn wait_not_busy(shared: &Arc<Shared>, bot_id: &str) -> Option<String> {
    let deadline = std::time::Instant::now() + BUSY_GRACE;
    let mut state = lock(&shared.inner);
    loop {
        let run_id = shared.attribution.busy(bot_id)?;
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Some(run_id);
        }
        state = match shared.changed.wait_timeout(state, remaining) {
            Ok((guard, _)) => guard,
            Err(poisoned) => poisoned.into_inner().0,
        };
    }
}

/// The agent's workspace, which must exist. The seed main agent, before setup
/// writes its config, has none and runs in ZeroClaw's own agent folder.
fn workspace(
    app_data: &std::path::Path,
    bot: Option<&crate::bots::config::BotConfig>,
) -> Result<Option<PathBuf>, SupervisorError> {
    let Some(bot) = bot else {
        return Ok(None);
    };
    crate::bots::config::workspace_dir(app_data, bot)
        .map(Some)
        .map_err(|message| SupervisorError::Agent {
            code: "workspace_missing",
            message,
        })
}

fn ensure_rendered(shared: &Arc<Shared>, bot_id: &str) -> Result<(), SupervisorError> {
    let desired = crate::provider::zeroclaw::render_for_engine(
        &shared.config.app_data,
        &shared.proxy_base,
        shared.config.bridge_command.as_deref(),
    )
    .map_err(|message| SupervisorError::Agent {
        code: "agent_config_invalid",
        message,
    })?;
    let current = lock(&shared.rendered_config).clone();
    if desired.text == current && is_rendered(shared, bot_id) {
        return Ok(());
    }
    let live = {
        let state = lock(&shared.inner);
        state.runs.iter().any(|run| !run.state.is_terminal())
    };
    if live {
        return Err(SupervisorError::Agent {
            code: "agent_not_loaded",
            message: format!("agent {bot_id} is loaded into the engine when the current run ends"),
        });
    }
    reload(shared)?;
    if is_rendered(shared, bot_id) {
        return Ok(());
    }
    Err(SupervisorError::Agent {
        code: "unknown_bot",
        message: format!("unknown agent {bot_id}"),
    })
}

fn is_rendered(shared: &Arc<Shared>, bot_id: &str) -> bool {
    lock(&shared.rendered_agents)
        .iter()
        .any(|agent| agent == bot_id)
}

/// Restarts the engine so its config renders the current agent set. Saved
/// ZeroClaw sessions survive the restart and can be reopened.
fn reload(shared: &Arc<Shared>) -> Result<(), SupervisorError> {
    shared
        .log
        .note("reloading the engine for a changed agent set");
    super::lifecycle::stop_locked(shared)?;
    {
        let mut state = lock(&shared.inner);
        state.request_start();
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
    spawn_child_locked(shared, true).map(|_| ())
}

/// Each agent's proxy token reaches ZeroClaw only through its environment,
/// rotated at every start, so a token from an earlier engine is refused.
pub(crate) fn add_agent_tokens(
    shared: &Arc<Shared>,
    binary: &Path,
    agents: &[String],
    command: &mut Command,
) -> Result<(), SupervisorError> {
    let tokens = shared
        .attribution
        .rotate_agents(agents)
        .map_err(|message| SupervisorError::Spawn {
            binary: binary.to_path_buf(),
            message,
        })?;
    for (agent_id, token) in tokens {
        command.env(crate::provider::zeroclaw::key_env(&agent_id), token);
    }
    Ok(())
}

/// Open the single bridge claim window for this run's offered tools.
pub(super) fn open_bridge_slot<'a>(
    shared: &'a Arc<Shared>,
    run_id: &str,
    turn: &PromptTurn,
) -> Option<crate::agent_bridge::SlotGuard<'a>> {
    shared.config.bridge_command.as_ref()?;
    let tools = crate::agent_bridge::offered_for_bot(
        &shared.config.app_data,
        &shared.store,
        crate::agent_bridge::catalog(),
        &turn.bot_id,
    )
    .unwrap_or_else(|error| {
        let message = format!("agent bridge: no tools offered: {error}");
        shared.log.line("supervisor", &message);
        Vec::new()
    });
    match shared.bridge.open_slot(run_id, &turn.bot_id, tools) {
        Ok(guard) => Some(guard),
        Err(error) => {
            shared
                .log
                .line("supervisor", &format!("agent bridge: {error}"));
            None
        }
    }
}

impl super::Supervisor {
    /// Takes an archived agent out of service at once: its proxy token is
    /// withdrawn, so a turn already in flight can make no further model call,
    /// its live run is cancelled, and the running engine no longer counts as
    /// rendering it, so a restore reloads the engine with a fresh token.
    /// Returns the cancelled run, if there was one.
    pub fn retire_agent(&self, bot_id: &str) -> Result<Option<String>, SupervisorError> {
        self.shared
            .attribution
            .revoke(&crate::provider::proxy::Principal::Agent(
                bot_id.to_string(),
            ));
        lock(&self.shared.rendered_agents).retain(|agent| agent != bot_id);
        let Some(run_id) = self.shared.attribution.busy(bot_id) else {
            return Ok(None);
        };
        self.cancel_run(&run_id)?;
        Ok(Some(run_id))
    }
}
