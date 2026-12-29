use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use crate::json::Json;
use crate::policy::PolicyGate;
use crate::provider::proxy::{ProxyAttribution, ProxyServer};
use crate::store::{Store, TerminalRun, TerminalState};

use super::acp::{self, AcpMessage, RpcError};
use super::logs::LogFile;
use super::paths;
use super::pin::PinError;
use super::state::{FailureKind, RunState, Tracker};
use super::{Pin, SupervisorConfig, SupervisorError};

mod barrier;
pub(crate) mod child;
mod config;
mod permission;

pub(crate) use child::{kill_current, spawn_child_locked, wait_for_child_gone};

pub(crate) type InboundObserver = Arc<dyn Fn(&str) + Send + Sync>;

pub(crate) struct Shared {
    pub config: SupervisorConfig,
    pub inner: Mutex<Tracker>,
    pub changed: Condvar,
    pub pending: Mutex<HashMap<u64, Sender<Result<Json, AcpError>>>>,
    pub next_id: AtomicU64,
    pub run_counter: AtomicU64,
    pub generation: AtomicU64,
    pub current: Mutex<Option<CurrentChild>>,
    pub operation: Mutex<()>,
    pub log: LogFile,
    pub store: Arc<Store>,
    pub inbound: Mutex<Option<InboundObserver>>,
    pub policy: Arc<PolicyGate>,
    pub push: Arc<crate::push::PushService>,
    pub private: Arc<crate::private::PrivateRuns>,
    pub shutdown: AtomicBool,
    pub proxy_base: String,
    pub attribution: Arc<ProxyAttribution>,
    pub proxy: ProxyServer,
    pub persistent: Arc<crate::persistent::PersistentRegistry>,
    pub bridge: Arc<crate::agent_bridge::Registry>,
    /// Agent ids the running child's config renders and holds tokens for.
    pub rendered_agents: Mutex<Vec<String>>,
    /// The exact config text the running child was started with, so a change
    /// to delegates, model choice or the agent set reloads the engine.
    pub rendered_config: Mutex<String>,
    pub sessions: Mutex<super::sessions::SessionPool>,
    /// Prompt state per run, so a cancel that arrives before the prompt is
    /// sent stops the run instead of reaching an idle session.
    pub prompts: Mutex<super::turn::PromptGate>,
}

impl Shared {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: SupervisorConfig,
        tracker: Tracker,
        log: LogFile,
        store: Arc<Store>,
        policy: Arc<PolicyGate>,
        push: Arc<crate::push::PushService>,
        private: Arc<crate::private::PrivateRuns>,
        proxy_base: String,
        attribution: Arc<ProxyAttribution>,
        proxy: ProxyServer,
    ) -> Self {
        Self {
            config,
            inner: Mutex::new(tracker),
            changed: Condvar::new(),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            run_counter: AtomicU64::new(1),
            generation: AtomicU64::new(0),
            current: Mutex::new(None),
            operation: Mutex::new(()),
            log,
            store,
            inbound: Mutex::new(None),
            policy,
            push,
            private,
            shutdown: AtomicBool::new(false),
            proxy_base,
            attribution,
            proxy,
            persistent: Arc::new(crate::persistent::PersistentRegistry::new()),
            bridge: Arc::new(crate::agent_bridge::Registry::new()),
            rendered_agents: Mutex::new(Vec::new()),
            rendered_config: Mutex::new(String::new()),
            sessions: Mutex::new(Default::default()),
            prompts: Mutex::new(Default::default()),
        }
    }

    pub fn set_inbound_observer(&self, observer: Option<InboundObserver>) {
        *lock(&self.inbound) = observer;
    }

    pub fn observe_inbound(&self, line: &str) {
        let observer = lock(&self.inbound).clone();
        if let Some(observer) = observer {
            observer(line);
        }
    }
}

#[derive(Clone)]
pub(crate) struct CurrentChild {
    pub generation: u64,
    pub pid: u32,
    pub child: Arc<Mutex<Child>>,
    pub writer: Sender<WriterCommand>,
}

pub(crate) enum WriterCommand {
    Line(String),
    Close,
}

#[derive(Clone, Debug)]
pub(crate) enum AcpError {
    Disconnected,
    Timeout,
    Rpc(RpcError),
}

impl fmt::Display for AcpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disconnected => formatter.write_str("ACP channel closed"),
            Self::Timeout => formatter.write_str("ACP request timed out"),
            Self::Rpc(error) => write!(formatter, "ACP error {}: {}", error.code, error.message),
        }
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub(crate) fn persist_locked(shared: &Arc<Shared>, state: &mut Tracker) {
    release_finished_attribution(shared, state);
    state.state_error = sync_terminal_runs(shared, state);
    finish_private_runs(shared, state);
    let text = state
        .status(shared.log.path().to_path_buf())
        .to_json()
        .to_string();
    if let Err(error) = paths::write_atomic(&paths::state_path(&shared.config.app_data), &text) {
        let message = format!("cannot write supervisor state: {error}");
        eprintln!("hutch supervisor: {message}");
        state.state_error = Some(message);
    }
}

/// Drops proxy attribution for agent runs that ended or that this tracker no
/// longer knows, so a late model call is never billed to a finished run.
fn release_finished_attribution(shared: &Arc<Shared>, state: &Tracker) {
    for run_id in shared.attribution.agent_runs() {
        let live = state
            .runs
            .iter()
            .any(|run| run.run_id == run_id && !run.state.is_terminal());
        if !live {
            shared.attribution.finish(&run_id);
        }
    }
}

fn sync_terminal_runs(shared: &Arc<Shared>, state: &Tracker) -> Option<String> {
    let mut failure = None;
    for run in &state.runs {
        if run.private {
            continue;
        }
        let terminal = match run.state {
            RunState::Interrupted => TerminalState::Interrupted,
            RunState::Cancelled => TerminalState::Cancelled,
            RunState::Failed => TerminalState::Failed,
            RunState::Completed => TerminalState::Completed,
            RunState::Starting | RunState::Running => continue,
        };
        if !shared.persistent.is_persistent(&run.run_id) {
            shared.bridge.revoke_run(&run.run_id);
        }
        let record = TerminalRun {
            run_id: run.run_id.clone(),
            state: terminal,
            detail: run.detail.clone().unwrap_or_default(),
            ended_at: run
                .ended_at
                .clone()
                .unwrap_or_else(crate::time::now_rfc3339),
        };
        if let Err(error) = shared.store.end_run(&record) {
            let message = format!("transcript store: {error}");
            eprintln!("hutch supervisor: {message}");
            failure.get_or_insert(message);
        }
    }
    failure
}

fn finish_private_runs(shared: &Arc<Shared>, state: &Tracker) {
    for run in &state.runs {
        if !run.private {
            continue;
        }
        let (terminal, reason) = match run.state {
            RunState::Completed => (crate::private::PrivateState::Completed, Some("end_turn")),
            RunState::Cancelled => (crate::private::PrivateState::Cancelled, Some("cancelled")),
            RunState::Interrupted => (crate::private::PrivateState::Interrupted, Some("error")),
            RunState::Failed => (crate::private::PrivateState::Failed, Some("error")),
            RunState::Starting | RunState::Running => continue,
        };
        shared.private.finish(&run.run_id, terminal, reason);
    }
}

/// The engine binary, its pin and the config directory ZeroClaw reads, for
/// probes that run the same binary the supervisor starts.
pub(crate) fn engine(shared: &Arc<Shared>) -> Result<(PathBuf, Pin, PathBuf), SupervisorError> {
    let (binary, pin) = resolve_binary(shared)?;
    let config_dir = shared
        .config
        .config_dir
        .clone()
        .unwrap_or_else(|| crate::supervisor::paths::config_dir(&shared.config.app_data));
    Ok((binary, pin, config_dir))
}

fn resolve_binary(shared: &Arc<Shared>) -> Result<(PathBuf, Pin), SupervisorError> {
    if let Some(binary) = &shared.config.binary {
        return Ok((binary.clone(), shared.config.pin.clone()));
    }
    let state = lock(&shared.inner);
    if let Some(installed) = &state.installed {
        return Ok((installed.active_path.clone(), installed.active.clone()));
    }
    let expected = shared.config.pin.binary_path(&shared.config.app_data);
    Err(SupervisorError::MissingBinary { path: expected })
}

fn failure_kind(error: &PinError) -> FailureKind {
    match error {
        PinError::Missing(_) => FailureKind::MissingBinary,
        PinError::SizeMismatch { .. } | PinError::HashMismatch { .. } => FailureKind::HashMismatch,
        _ => FailureKind::SpawnFailed,
    }
}

fn record_failure(shared: &Arc<Shared>, kind: FailureKind, message: String) {
    let tail = shared.log.tail(shared.config.log_tail_lines);
    {
        let mut state = lock(&shared.inner);
        state.fail(kind, message.clone(), tail);
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
    shared.log.note(&message);
}

pub(crate) fn request(
    shared: &Arc<Shared>,
    method: &str,
    params: Json,
    timeout: std::time::Duration,
) -> Result<Json, AcpError> {
    let pending = submit(shared, method, params)?;
    await_reply(shared, pending, timeout)
}

pub(crate) type PendingReply = (u64, std::sync::mpsc::Receiver<Result<Json, AcpError>>);

/// Queues a request for the child and returns its pending reply. The line is
/// written in submission order, so a later notification follows it.
pub(crate) fn submit(
    shared: &Arc<Shared>,
    method: &str,
    params: Json,
) -> Result<PendingReply, AcpError> {
    let id = shared
        .next_id
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let (sender, receiver) = std::sync::mpsc::channel();
    lock(&shared.pending).insert(id, sender);
    let line = acp::request(id, method, params);
    let sent = {
        let current = lock(&shared.current);
        match current.as_ref() {
            Some(child) => child.writer.send(WriterCommand::Line(line)).is_ok(),
            None => false,
        }
    };
    if !sent {
        lock(&shared.pending).remove(&id);
        return Err(AcpError::Disconnected);
    }
    Ok((id, receiver))
}

pub(crate) fn await_reply(
    shared: &Arc<Shared>,
    (id, receiver): PendingReply,
    timeout: std::time::Duration,
) -> Result<Json, AcpError> {
    match receiver.recv_timeout(timeout) {
        Ok(outcome) => outcome,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            lock(&shared.pending).remove(&id);
            Err(AcpError::Timeout)
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(AcpError::Disconnected),
    }
}

fn deliver(shared: &Arc<Shared>, id: &Json, result: Option<Json>, error: Option<RpcError>) {
    let Some(id) = id.as_u64() else {
        shared
            .log
            .line("supervisor", "ACP response has a non-numeric id");
        return;
    };
    let sender = lock(&shared.pending).remove(&id);
    if let Some(sender) = sender {
        let outcome = match error {
            Some(error) => Err(AcpError::Rpc(error)),
            None => Ok(result.unwrap_or(Json::Null)),
        };
        let _ = sender.send(outcome);
    }
}

pub(crate) fn handle_incoming(shared: &Arc<Shared>, line: &str) {
    if super::sessions::absorb_replay(shared, line) {
        return;
    }
    shared.observe_inbound(line);
    match acp::parse_message(line) {
        Ok(AcpMessage::Response { id, result, error }) => deliver(shared, &id, result, error),
        Ok(AcpMessage::Request { id, method, params }) => {
            if method == "session/request_permission" {
                let shared = Arc::clone(shared);
                thread::spawn(move || permission::handle_permission(&shared, id, params));
            } else {
                let message = format!("unsupported client request {method}");
                shared.log.line("supervisor", &message);
                send_line(shared, acp::error_response(&id, -32601, &message));
            }
        }
        Ok(_) => {}
        Err(error) => shared
            .log
            .line("supervisor", &format!("malformed ACP output: {error}")),
    }
}

pub(crate) fn send_line(shared: &Arc<Shared>, line: String) {
    let current = lock(&shared.current);
    let Some(current) = current.as_ref() else {
        shared
            .log
            .line("supervisor", "no ACP child to receive a response");
        return;
    };
    if current.writer.send(WriterCommand::Line(line)).is_err() {
        shared
            .log
            .line("supervisor", "ACP writer closed before a response was sent");
    }
}
