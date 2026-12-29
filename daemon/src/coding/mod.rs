//! First-class coding workspace backend for OpenCode and Command Code.
//!
//! Engines speak native ACP over stdio behind a Hutch-owned session manager.
//! This domain owns workspace registration, process/session lifecycle, policy
//! enforcement for engine permission prompts, transcript events and local Git
//! inspection; it never adds an engine to the C4 provider directory.

mod api;
mod caps;
mod caps_options;
mod caps_parse;
mod checks;
mod checks_exec;
mod checks_view;
mod commandcode;
mod engine;
mod engine_state;
mod error;
mod events;
mod events_update;
mod events_util;
mod git;
mod git_commit;
mod git_commit_record;
mod git_diff;
mod git_ops;
mod git_run;
mod git_write;
mod opencode;
mod permission;
mod permission_actions;
mod permission_guard;
mod permission_infer;
mod permission_normalize;
mod policy_allowlist;
mod pool;
mod pool_lifecycle;
mod probe;
mod process;
mod process_io;
mod process_stderr;
mod protocol;
mod runtime;
mod runtime_live;
mod runtime_open;
mod runtime_record;
mod runtime_turn;
mod selections;
mod session;
mod state;
#[cfg(test)]
mod tests;
mod turn;
mod turn_finish;
mod views;
mod workspace;
mod workspace_record;
mod workspace_validate;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::policy::PolicyGate;
use crate::provider::CredentialStore;
use crate::provider::proxy::ProxyAttribution;
use crate::store::Store;

pub use error::CodingError;
pub use runtime::CreateSessionRequest;
pub use session::SessionRecord;
pub use state::CodingServiceSettings;
pub(crate) use state::{ActiveTurn, CancelState, Inner, LiveSession, ProcessKey};

pub struct CodingWorkspace {
    pub(crate) app_data: PathBuf,
    pub(crate) store: Arc<Store>,
    pub(crate) policy: Arc<PolicyGate>,
    pub(crate) attribution: Arc<ProxyAttribution>,
    pub(crate) proxy_base: String,
    pub(crate) credentials: Arc<dyn CredentialStore>,
    pub(crate) settings: CodingServiceSettings,
    pub(crate) workspaces: workspace::WorkspaceRegistry,
    pub(crate) sessions: session::SessionIndex,
    pub(crate) inner: Mutex<Inner>,
    pub(crate) counter: AtomicU64,
    pub(crate) shutdown: AtomicBool,
    pub(crate) turn_joins: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl CodingWorkspace {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        app_data: PathBuf,
        store: Arc<Store>,
        policy: Arc<PolicyGate>,
        attribution: Arc<ProxyAttribution>,
        proxy_base: String,
        credentials: Arc<dyn CredentialStore>,
        settings: CodingServiceSettings,
    ) -> Arc<Self> {
        std::fs::create_dir_all(app_data.join("coding")).ok();
        let workspaces = workspace::WorkspaceRegistry::open(&app_data);
        let sessions = session::SessionIndex::open(&app_data, &store);
        Arc::new(Self {
            app_data,
            store,
            policy,
            attribution,
            proxy_base,
            credentials,
            settings,
            workspaces,
            sessions,
            inner: Mutex::new(Inner {
                processes: HashMap::new(),
                live_sessions: HashMap::new(),
                active_runs: HashMap::new(),
                probes: HashMap::new(),
                next_process: 1,
            }),
            counter: AtomicU64::new(1),
            shutdown: AtomicBool::new(false),
            turn_joins: Mutex::new(Vec::new()),
        })
    }

    pub fn next_id(&self, prefix: &str) -> String {
        format!(
            "{prefix}-{}-{}",
            crate::time::unix_millis(),
            self.counter.fetch_add(1, Ordering::SeqCst)
        )
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst)
    }
}

impl Drop for CodingWorkspace {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
