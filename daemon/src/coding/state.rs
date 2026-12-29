//! Shared coding workspace state and pool keys.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::json::Json;

use super::engine::{AuthMode, EngineId, ModelSource};
use super::process::Process;

#[derive(Clone, Debug)]
pub struct CodingServiceSettings {
    pub opencode_binary: Option<PathBuf>,
    pub command_code_binary: Option<PathBuf>,
    pub start_timeout: Duration,
    pub turn_timeout: Duration,
    pub teardown_timeout: Duration,
    pub idle_close: Duration,
    pub max_processes: usize,
    pub max_sessions_per_process: usize,
    pub zdr: bool,
}

impl Default for CodingServiceSettings {
    fn default() -> Self {
        Self {
            opencode_binary: None,
            command_code_binary: None,
            start_timeout: Duration::from_secs(20),
            turn_timeout: Duration::from_secs(3_600),
            teardown_timeout: Duration::from_secs(3),
            idle_close: Duration::from_secs(600),
            max_processes: 6,
            max_sessions_per_process: 10,
            zdr: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ProcessKey {
    pub engine: EngineId,
    pub workspace: PathBuf,
    pub auth_mode: AuthMode,
    pub model_source: ModelSource,
    pub trusted: bool,
}

impl ProcessKey {
    pub fn id(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}",
            self.engine.as_str(),
            self.auth_mode.as_str(),
            self.model_source.as_str(),
            self.trusted,
            self.workspace.to_string_lossy()
        )
    }

    pub fn runtime_hash(&self) -> String {
        crate::sha256::sha256_hex(self.id().as_bytes())
            .chars()
            .take(20)
            .collect()
    }
}

pub(crate) struct CancelState {
    pub requested: AtomicBool,
    pub cancel_sent: AtomicBool,
}

pub(crate) struct ActiveTurn {
    pub run_id: String,
    pub deadline: Mutex<Option<Instant>>,
}

pub(crate) struct LiveSession {
    pub session_id: String,
    pub engine_session_id: String,
    pub process_key: String,
    pub workspace: PathBuf,
    pub active: Mutex<Option<ActiveTurn>>,
    pub last_used: Mutex<Instant>,
}

pub(crate) struct Inner {
    pub processes: HashMap<String, Arc<Process>>,
    pub live_sessions: HashMap<String, Arc<LiveSession>>,
    pub active_runs: HashMap<String, (String, Arc<CancelState>)>,
    pub probes: HashMap<String, Json>,
    pub next_process: u64,
}
