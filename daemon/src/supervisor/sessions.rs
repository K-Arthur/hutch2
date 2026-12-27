//! The session pool: which ZeroClaw session serves each (conversation,
//! agent), and how many sessions are open at once.
//!
//! A conversation turn reuses its live session, reopens a saved one with
//! `session/load` after an idle close or an engine restart, or opens a new
//! one. A run with no conversation gets a one-turn session that is closed
//! when the run ends. ZeroClaw caps open sessions at 10 and counts every
//! session until `session/close`, so the pool keeps at most `cap` open and
//! closes the least recently used idle one to make room.
//!
//! While `session/load` runs, ZeroClaw replays the session's history as
//! ordinary `session/update` notifications with no marker. The pool marks the
//! session as replaying until the response and the reader counts and drops
//! those updates, so a reopen never stores the history twice.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::json::Json;

use super::acp;
use super::agents::AgentSession;
use super::runtime::{Shared, lock, request};
use super::{PromptTurn, SupervisorError};

/// Live sessions kept open by default; ZeroClaw's own cap is 10.
pub const DEFAULT_POOL_CAP: usize = 4;
/// A conversation session idle this long is closed; the next turn reopens it.
pub const IDLE_CLOSE: Duration = Duration::from_secs(15 * 60);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);
/// ZeroClaw answers `session/close` for an unknown session with this code.
const SESSION_NOT_FOUND: i64 = -32002;

/// The conversation a turn belongs to and the ZeroClaw session it last used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationSession {
    pub conversation_id: String,
    pub known_session: Option<String>,
}

/// How a run's session was obtained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionOpening {
    /// `new`, `load` or `reuse`.
    pub method: &'static str,
    /// Updates ZeroClaw replayed on `session/load`; never stored.
    pub replayed: u32,
    /// Why a known session could not be reopened, when a new one replaced it.
    pub lost: Option<String>,
}

#[derive(Default)]
pub(crate) struct SessionPool {
    entries: HashMap<String, PoolEntry>,
    one_turn: HashMap<String, (String, u64)>,
    replaying: HashMap<String, u32>,
    cap: Option<usize>,
}

struct PoolEntry {
    session_id: String,
    generation: u64,
    busy_run: Option<String>,
    last_used: Instant,
}

pub(crate) fn key(conversation_id: &str, agent_id: &str) -> String {
    format!("conv:{conversation_id}:agent:{agent_id}")
}

impl SessionPool {
    fn cap(&self) -> usize {
        self.cap.unwrap_or(DEFAULT_POOL_CAP)
    }

    fn open_count(&self, generation: u64) -> usize {
        let pooled = self
            .entries
            .values()
            .filter(|entry| entry.generation == generation)
            .count();
        let one_turn = self
            .one_turn
            .values()
            .filter(|(_, entry_generation)| *entry_generation == generation)
            .count();
        pooled + one_turn
    }

    /// The least recently used idle session of this engine, removed from the
    /// pool so the caller can close it.
    fn evict_idle(&mut self, generation: u64) -> Option<String> {
        let key = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.generation == generation && entry.busy_run.is_none())
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone())?;
        self.entries.remove(&key).map(|entry| entry.session_id)
    }
}

/// Counts and drops a `session/update` replayed during `session/load`.
pub(crate) fn absorb_replay(shared: &Shared, line: &str) -> bool {
    let mut pool = lock(&shared.sessions);
    if pool.replaying.is_empty() || !line.contains("\"session/update\"") {
        return false;
    }
    let Ok(message) = crate::json::parse(line) else {
        return false;
    };
    let session = message
        .get("params")
        .and_then(|params| params.get("sessionId"))
        .and_then(Json::as_str);
    match session.and_then(|session| pool.replaying.get_mut(session)) {
        Some(count) => {
            *count += 1;
            true
        }
        None => false,
    }
}

/// Opens, reuses or reloads the session for one run.
pub(crate) fn open_for_run(
    shared: &Arc<Shared>,
    run_id: &str,
    turn: &PromptTurn,
    agent: &AgentSession,
) -> Result<(String, SessionOpening), SupervisorError> {
    let generation = shared.generation.load(Ordering::SeqCst);
    let Some(conversation) = turn.conversation.as_ref() else {
        let session = open_new(shared, agent, generation)?;
        lock(&shared.sessions)
            .one_turn
            .insert(run_id.to_string(), (session.clone(), generation));
        return Ok((session, opening("new", 0, None)));
    };
    let key = key(&conversation.conversation_id, &turn.bot_id);
    if let Some(session) = reuse(shared, &key, run_id, generation) {
        return Ok((session, opening("reuse", 0, None)));
    }
    let (session, opened) = match conversation.known_session.as_deref() {
        Some(known) => match load(shared, known, agent, generation) {
            Ok(replayed) => (known.to_string(), opening("load", replayed, None)),
            Err(reason) => (
                open_new(shared, agent, generation)?,
                opening("new", 0, Some(reason)),
            ),
        },
        None => (
            open_new(shared, agent, generation)?,
            opening("new", 0, None),
        ),
    };
    lock(&shared.sessions).entries.insert(
        key,
        PoolEntry {
            session_id: session.clone(),
            generation,
            busy_run: Some(run_id.to_string()),
            last_used: Instant::now(),
        },
    );
    Ok((session, opened))
}

fn opening(method: &'static str, replayed: u32, lost: Option<String>) -> SessionOpening {
    SessionOpening {
        method,
        replayed,
        lost,
    }
}

fn reuse(shared: &Arc<Shared>, key: &str, run_id: &str, generation: u64) -> Option<String> {
    let mut pool = lock(&shared.sessions);
    let entry = pool.entries.get_mut(key)?;
    if entry.generation != generation {
        pool.entries.remove(key);
        return None;
    }
    if entry.busy_run.is_some() {
        return None;
    }
    entry.busy_run = Some(run_id.to_string());
    entry.last_used = Instant::now();
    Some(entry.session_id.clone())
}

fn open_new(
    shared: &Arc<Shared>,
    agent: &AgentSession,
    generation: u64,
) -> Result<String, SupervisorError> {
    make_room(shared, generation)?;
    let result = request(
        shared,
        "session/new",
        acp::session_new_params(&agent.alias, agent.cwd.as_deref()),
        shared.config.start_timeout,
    )
    .map_err(|error| SupervisorError::Acp {
        message: format!("session/new failed: {error}"),
    })?;
    acp::session_id(&result).ok_or_else(|| SupervisorError::Acp {
        message: "session/new returned no sessionId".to_string(),
    })
}

/// Reopens a saved session; returns how many updates ZeroClaw replayed.
fn load(
    shared: &Arc<Shared>,
    session: &str,
    agent: &AgentSession,
    generation: u64,
) -> Result<u32, String> {
    make_room(shared, generation).map_err(|error| error.to_string())?;
    lock(&shared.sessions)
        .replaying
        .insert(session.to_string(), 0);
    let result = request(
        shared,
        "session/load",
        acp::session_load_params(session, agent.cwd.as_deref()),
        LOAD_TIMEOUT,
    );
    let replayed = lock(&shared.sessions)
        .replaying
        .remove(session)
        .unwrap_or(0);
    result
        .map(|_| replayed)
        .map_err(|error| format!("session/load failed: {error}"))
}

fn make_room(shared: &Arc<Shared>, generation: u64) -> Result<(), SupervisorError> {
    loop {
        let evicted = {
            let mut pool = lock(&shared.sessions);
            pool.one_turn
                .retain(|_, (_, opened_in)| *opened_in == generation);
            if pool.open_count(generation) < pool.cap() {
                return Ok(());
            }
            pool.evict_idle(generation)
        };
        let Some(session) = evicted else {
            return Err(SupervisorError::Agent {
                code: "session_pool_full",
                message: "every open engine session is answering; the turn waits for one"
                    .to_string(),
            });
        };
        close(shared, &session);
    }
}

/// Closes a session, treating an unknown session as already closed.
pub(crate) fn close(shared: &Arc<Shared>, session: &str) {
    let params = Json::object(vec![("sessionId", Json::string(session))]);
    match request(shared, "session/close", params, CLOSE_TIMEOUT) {
        Ok(_) => {}
        Err(super::runtime::AcpError::Rpc(error)) if error.code == SESSION_NOT_FOUND => {}
        Err(error) => shared
            .log
            .line("supervisor", &format!("session/close {session}: {error}")),
    }
}

/// Called when a run ends: a one-turn session is closed, a conversation
/// session becomes idle and stays open for the next turn.
pub(crate) fn release_run(shared: &Arc<Shared>, run_id: &str) {
    let one_turn = {
        let mut pool = lock(&shared.sessions);
        for entry in pool.entries.values_mut() {
            if entry.busy_run.as_deref() == Some(run_id) {
                entry.busy_run = None;
                entry.last_used = Instant::now();
            }
        }
        pool.one_turn.remove(run_id)
    };
    let generation = shared.generation.load(Ordering::SeqCst);
    if let Some((session, opened_in)) = one_turn
        && opened_in == generation
    {
        close(shared, &session);
    }
}

/// Closes conversation sessions idle for longer than `idle`, and the sessions
/// of one conversation when `conversation_id` is given (archive).
pub(crate) fn close_idle(shared: &Arc<Shared>, idle: Duration, conversation_id: Option<&str>) {
    let generation = shared.generation.load(Ordering::SeqCst);
    let prefix = conversation_id.map(|id| format!("conv:{id}:agent:"));
    let sessions: Vec<String> = {
        let mut pool = lock(&shared.sessions);
        let keys: Vec<String> = pool
            .entries
            .iter()
            .filter(|(key, entry)| {
                let matches = match &prefix {
                    Some(prefix) => key.starts_with(prefix),
                    None => entry.last_used.elapsed() >= idle,
                };
                entry.busy_run.is_none() && (entry.generation != generation || matches)
            })
            .map(|(key, _)| key.clone())
            .collect();
        keys.iter()
            .filter_map(|key| pool.entries.remove(key))
            .filter(|entry| entry.generation == generation)
            .map(|entry| entry.session_id)
            .collect()
    };
    for session in sessions {
        close(shared, &session);
    }
}

impl super::Supervisor {
    /// Closes conversation sessions idle for `IDLE_CLOSE`; their next turn
    /// reopens them with `session/load`.
    pub fn close_idle_sessions(&self) {
        close_idle(&self.shared, IDLE_CLOSE, None);
    }

    /// Closes the idle sessions of one conversation, as on archive.
    pub fn close_conversation_sessions(&self, conversation_id: &str) {
        close_idle(&self.shared, Duration::ZERO, Some(conversation_id));
    }

    /// Sets how many engine sessions may be open at once (1 to 10).
    pub fn set_session_cap(&self, cap: usize) {
        lock(&self.shared.sessions).cap = Some(cap.clamp(1, 10));
    }
}
