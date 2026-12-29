//! Conversations: persistent threads of messages between the user, agents
//! and channel peers, stored as C3 1.6 records.
//!
//! This module decides who answers a message and when; it never calls the
//! engine, providers or tools. Turns start through a `TurnRunner` that the
//! channel provides, which runs them as ordinary runs with the
//! conversation's engine session, so policy and the proxy see every turn the
//! way they see any run.

mod dispatch;
pub mod events;
mod group;
mod handoff;
mod import;
mod mentions;
mod now;
mod ops;
mod queue;
mod records;
mod reply;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_group;
#[cfg(test)]
mod tests_import;
mod view;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use crate::json::Json;
use crate::store::Store;
use crate::supervisor::SessionOpening;

pub use group::{MAX_GROUP_AGENTS, MAX_ROUNDS};
pub use handoff::{HandedOff, HandoffRequest, MAX_HANDOFF_ITEMS};
pub use import::{ImportChat, ImportReport, MAX_IMPORT_CHATS};
pub use mentions::stated_intent;
pub use now::PostOutcome;
pub(crate) use ops::store_error;
pub use ops::{CreateRequest, PostRequest, Posted};
pub use queue::MAX_QUEUED;
pub use view::{conversation_json, message_json};

/// The largest message text a conversation accepts, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 32 * 1024;
/// Store source for every record this module writes.
pub(crate) const SOURCE: &str = "hutch:conversations";

/// What a run started for a turn should also record, as channel and
/// scheduler runs do today.
#[derive(Clone, Debug, Default)]
pub struct TurnExtras {
    pub origin_channel: Option<String>,
    pub origin_ref: Option<String>,
    pub channel_record: Option<Json>,
    pub run_record: Option<RunRecordSpec>,
}

#[derive(Clone, Debug)]
pub struct RunRecordSpec {
    pub source: &'static str,
    pub reason: &'static str,
    pub raw: Json,
}

pub struct TurnStart {
    pub agent_id: String,
    pub prompt: String,
    pub conversation_id: String,
    pub known_session: Option<String>,
    /// Earlier messages, sent ahead of the prompt only when the engine has
    /// to open a new session for a conversation that already has history.
    pub seed: Option<String>,
    pub extras: TurnExtras,
}

pub struct TurnStarted {
    pub run_id: String,
    pub session_id: Option<String>,
    pub opening: Option<SessionOpening>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

impl ConversationError {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    /// A refusal the queue waits out instead of ending the turn.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.code,
            "agent_busy" | "session_pool_full" | "engine_not_ready" | "agent_not_loaded"
        )
    }
}

/// Starts and cancels turn runs. The channel implements it.
pub trait TurnRunner: Send + Sync {
    fn start(&self, turn: TurnStart) -> Result<TurnStarted, ConversationError>;
    fn cancel(&self, run_id: &str) -> Result<(), String>;
    fn close_sessions(&self, conversation_id: &str);
    fn close_idle_sessions(&self);
}

pub struct Conversations {
    store: Arc<Store>,
    app_data: PathBuf,
    queue: Mutex<queue::Queue>,
    create_lock: Mutex<()>,
    wake: Mutex<bool>,
    signal: Condvar,
    runner: OnceLock<Arc<dyn TurnRunner>>,
    hub: events::Hub,
    counter: AtomicU64,
    stop: AtomicBool,
}

impl Conversations {
    pub fn new(store: Arc<Store>, app_data: PathBuf) -> Arc<Self> {
        let conversations = Arc::new(Self {
            store: Arc::clone(&store),
            app_data,
            queue: Mutex::new(queue::Queue::default()),
            create_lock: Mutex::new(()),
            wake: Mutex::new(false),
            signal: Condvar::new(),
            runner: OnceLock::new(),
            hub: events::Hub::default(),
            counter: AtomicU64::new(1),
            stop: AtomicBool::new(false),
        });
        events::attach(&conversations, &store);
        conversations
    }

    pub fn app_data(&self) -> &std::path::Path {
        &self.app_data
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    pub fn hub(&self) -> &events::Hub {
        &self.hub
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
