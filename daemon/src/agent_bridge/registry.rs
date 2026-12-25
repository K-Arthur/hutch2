//! Credentials for the agent tool bridge.
//!
//! Two kinds exist and neither is the daemon token.
//!
//! * The bootstrap token lives only in the environment of the agent process.
//!   It can do one thing: claim the single session slot Hutch opens while it
//!   asks the agent for a session.
//! * A session token is minted by that claim. It names one run, one assistant
//!   and the tools offered to that run, and it dies with the run.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::channel::token;

/// Environment variable that carries the bootstrap token to the agent process.
pub const BOOTSTRAP_ENV: &str = "HUTCH_BRIDGE_TOKEN";
/// Environment variable that tells the bridge which app-data folder to read the
/// daemon's port from.
pub const APP_DATA_ENV: &str = "HUTCH_BRIDGE_APP_DATA";

const SESSION_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const SLOT_WAIT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    BadCredential,
    NoOpenSession,
    AlreadyClaimed,
}

impl Refusal {
    pub fn message(&self) -> &'static str {
        match self {
            Self::BadCredential => "the bridge credential is not valid",
            Self::NoOpenSession => "no session is opening for the agent bridge",
            Self::AlreadyClaimed => "the agent bridge session was already claimed",
        }
    }
}

/// What a session token may do: one run, one assistant, a fixed tool set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub run_id: String,
    pub bot_id: String,
    pub tools: Vec<String>,
}

struct Slot {
    grant: Grant,
    claimed: bool,
}

struct Session {
    grant: Grant,
    expires: Instant,
}

#[derive(Default)]
struct State {
    slot: Option<Slot>,
    sessions: HashMap<String, Session>,
}

pub struct Registry {
    bootstrap: String,
    slot_wait: Duration,
    state: Mutex<State>,
    changed: Condvar,
}

/// Closes the slot when the session request it covered is over.
pub struct SlotGuard<'a> {
    registry: &'a Registry,
}

impl Registry {
    pub fn new() -> Self {
        Self::with_slot_wait(SLOT_WAIT)
    }

    fn with_slot_wait(slot_wait: Duration) -> Self {
        Self {
            bootstrap: token::mint(),
            slot_wait,
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        }
    }

    /// The value to put in the agent process environment. It is never logged.
    pub fn bootstrap(&self) -> &str {
        &self.bootstrap
    }

    /// Open the one slot a bridge process may claim. Sessions open one at a
    /// time, so a second caller waits for the first to finish.
    pub fn open_slot(
        &self,
        run_id: &str,
        bot_id: &str,
        tools: Vec<String>,
    ) -> Result<SlotGuard<'_>, String> {
        let deadline = Instant::now() + self.slot_wait;
        let mut state = self.lock();
        while state.slot.is_some() {
            let now = Instant::now();
            if now >= deadline {
                return Err("another agent session is still opening".to_string());
            }
            let (next, _) = self
                .changed
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(|error| error.into_inner());
            state = next;
        }
        state.slot = Some(Slot {
            grant: Grant {
                run_id: run_id.to_string(),
                bot_id: bot_id.to_string(),
                tools,
            },
            claimed: false,
        });
        Ok(SlotGuard { registry: self })
    }

    /// Exchange the bootstrap token for a session token bound to the open slot.
    pub fn claim(&self, presented: &str) -> Result<(String, Grant), Refusal> {
        if !token::matches(&self.bootstrap, presented) {
            return Err(Refusal::BadCredential);
        }
        let mut state = self.lock();
        let slot = state.slot.as_mut().ok_or(Refusal::NoOpenSession)?;
        if slot.claimed {
            return Err(Refusal::AlreadyClaimed);
        }
        slot.claimed = true;
        let grant = slot.grant.clone();
        let session = token::mint();
        state.sessions.insert(
            session.clone(),
            Session {
                grant: grant.clone(),
                expires: Instant::now() + SESSION_TTL,
            },
        );
        Ok((session, grant))
    }

    pub fn resolve(&self, presented: &str) -> Option<Grant> {
        let mut state = self.lock();
        let now = Instant::now();
        state.sessions.retain(|_, session| session.expires > now);
        state
            .sessions
            .get(presented)
            .map(|session| session.grant.clone())
    }

    /// True when a session of this run was offered the tool.
    pub fn run_offers(&self, run_id: &str, tool: &str) -> bool {
        self.lock().sessions.values().any(|session| {
            session.grant.run_id == run_id && session.grant.tools.iter().any(|name| name == tool)
        })
    }

    /// End every session of a run. Called when the run reaches a terminal state.
    pub fn revoke_run(&self, run_id: &str) {
        self.lock()
            .sessions
            .retain(|_, session| session.grant.run_id != run_id);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        self.registry.lock().slot = None;
        self.registry.changed.notify_all();
    }
}

#[cfg(test)]
impl Registry {
    pub(crate) fn short_wait() -> Self {
        Self::with_slot_wait(Duration::from_millis(100))
    }
}
