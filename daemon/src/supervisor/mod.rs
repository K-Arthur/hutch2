//! The ZeroClaw daemon supervisor: install, start, stop, health-check, update
//! and log capture. Readiness is always the ACP initialize handshake.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

mod acp;
mod approvals;
mod install;
mod lifecycle;
mod logs;
mod pin;
mod runtime;
mod state;
mod turn;

pub mod paths;

pub use install::{InstalledRecord, UpdateReceipt, install_binary, installed_record};
pub use pin::Pin;

pub type InboundObserver = Arc<dyn Fn(&str) + Send + Sync>;
pub use state::{DaemonState, Failure, FailureKind, IntendedState, RunRecord, RunState, Status};

use crate::policy::PolicyGate;

use logs::LogFile;
use pin::PinError;
use state::Tracker;

#[derive(Clone, Debug)]
pub struct SupervisorConfig {
    pub app_data: PathBuf,
    pub binary: Option<PathBuf>,
    pub pin: Pin,
    pub config_dir: Option<PathBuf>,
    pub start_timeout: Duration,
    pub health_interval: Duration,
    pub health_timeout: Duration,
    pub stop_grace: Duration,
    pub restart_backoff: Duration,
    pub max_restarts: u32,
    pub log_tail_lines: usize,
}

impl SupervisorConfig {
    pub fn new(app_data: PathBuf) -> Self {
        Self {
            app_data,
            binary: None,
            pin: Pin::zeroclaw_spike(),
            config_dir: None,
            start_timeout: Duration::from_secs(10),
            health_interval: Duration::from_secs(10),
            health_timeout: Duration::from_secs(2),
            stop_grace: Duration::from_secs(3),
            restart_backoff: Duration::from_millis(250),
            max_restarts: 3,
            log_tail_lines: 40,
        }
    }

    fn validate(&self) -> Result<(), SupervisorError> {
        if self.app_data.as_os_str().is_empty() {
            return Err(SupervisorError::Config("app_data is empty".to_string()));
        }
        if self.start_timeout.is_zero()
            || self.health_interval.is_zero()
            || self.health_timeout.is_zero()
            || self.stop_grace.is_zero()
        {
            return Err(SupervisorError::Config(
                "timeouts and intervals must be non-zero".to_string(),
            ));
        }
        if self.log_tail_lines == 0 {
            return Err(SupervisorError::Config(
                "log_tail_lines must be non-zero".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct PromptTurn {
    pub prompt: String,
    pub bot_id: String,
    pub turn: u32,
    pub provider: String,
    pub model: String,
    pub routing_chain: Vec<String>,
    pub routing_index: u32,
    pub origin_channel: Option<String>,
}

impl PromptTurn {
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            bot_id: "default".to_string(),
            turn: 1,
            provider: "unconfigured".to_string(),
            model: "unconfigured".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            origin_channel: None,
        }
    }

    pub fn probe() -> Self {
        Self::new("probe: no prompt sent (S1.3 readiness check)")
    }
}

#[derive(Clone, Debug)]
pub struct StartReceipt {
    pub pid: u32,
    pub start_to_ready_ms: u64,
    pub restarted: bool,
}

#[derive(Clone, Debug)]
pub struct StopReceipt {
    pub was_running: bool,
}

#[derive(Debug)]
pub enum SupervisorError {
    Io {
        context: String,
        source: std::io::Error,
    },
    MissingBinary {
        path: PathBuf,
    },
    SizeMismatch {
        path: PathBuf,
        expected: u64,
        actual: u64,
    },
    HashMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },
    Spawn {
        binary: PathBuf,
        message: String,
    },
    Handshake {
        message: String,
    },
    NotReady {
        state: DaemonState,
    },
    AlreadyRunning,
    Install(String),
    State(String),
    Acp {
        message: String,
    },
    Store(String),
    Policy(String),
    StopFailed {
        message: String,
    },
    Config(String),
}

impl fmt::Display for SupervisorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::MissingBinary { path } => {
                write!(formatter, "missing ZeroClaw binary at {}", path.display())
            }
            Self::SizeMismatch {
                path,
                expected,
                actual,
            } => write!(
                formatter,
                "size mismatch for {}: expected {expected} bytes, got {actual}",
                path.display()
            ),
            Self::HashMismatch {
                path,
                expected,
                actual,
            } => write!(
                formatter,
                "sha256 mismatch for {}: expected {expected}, got {actual}",
                path.display()
            ),
            Self::Spawn { binary, message } => {
                write!(formatter, "could not start {}: {message}", binary.display())
            }
            Self::Handshake { message } => {
                write!(formatter, "initialize handshake failed: {message}")
            }
            Self::NotReady { state } => {
                write!(
                    formatter,
                    "supervisor is not ready (state {})",
                    state.as_str()
                )
            }
            Self::AlreadyRunning => formatter.write_str("supervisor is already running"),
            Self::Install(message) => write!(formatter, "install failed: {message}"),
            Self::State(message) => write!(formatter, "supervisor state error: {message}"),
            Self::Acp { message } => write!(formatter, "ACP error: {message}"),
            Self::Store(message) => write!(formatter, "transcript store: {message}"),
            Self::Policy(message) => write!(formatter, "policy: {message}"),
            Self::StopFailed { message } => write!(formatter, "stop failed: {message}"),
            Self::Config(message) => write!(formatter, "invalid supervisor config: {message}"),
        }
    }
}

impl std::error::Error for SupervisorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<PinError> for SupervisorError {
    fn from(error: PinError) -> Self {
        match error {
            PinError::Missing(path) => Self::MissingBinary { path },
            PinError::SizeMismatch {
                path,
                expected,
                actual,
            } => Self::SizeMismatch {
                path,
                expected,
                actual,
            },
            PinError::HashMismatch {
                path,
                expected,
                actual,
            } => Self::HashMismatch {
                path,
                expected,
                actual,
            },
            other => Self::Install(other.to_string()),
        }
    }
}

pub struct Supervisor {
    shared: Arc<runtime::Shared>,
}

impl Supervisor {
    pub fn new(config: SupervisorConfig) -> Result<Self, SupervisorError> {
        config.validate()?;
        paths::ensure_dirs(&config.app_data).map_err(|error| SupervisorError::Io {
            context: "create app-data directories".to_string(),
            source: error,
        })?;
        let log = LogFile::open(&paths::log_path(&config.app_data)).map_err(|error| {
            SupervisorError::Io {
                context: "open supervisor log".to_string(),
                source: error,
            }
        })?;
        let installed = install::read_installed(&config.app_data)?;
        let tracker = Tracker::new(config.max_restarts, installed);
        let store = Arc::new(
            crate::store::Store::open(paths::transcript_path(&config.app_data))
                .map_err(|error| SupervisorError::Store(error.to_string()))?,
        );
        let policy = Arc::new(
            PolicyGate::open(&config.app_data, Arc::clone(&store))
                .map_err(SupervisorError::Policy)?,
        );
        let shared = Arc::new(runtime::Shared::new(config, tracker, log, store, policy));
        {
            let mut state = runtime::lock(&shared.inner);
            runtime::persist_locked(&shared, &mut state);
        }
        lifecycle::spawn_health_thread(Arc::clone(&shared));
        Ok(Self { shared })
    }

    pub fn install(
        &mut self,
        source: &Path,
        pin: &Pin,
    ) -> Result<InstalledRecord, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        let record = install::install_binary(&self.shared.config.app_data, source, pin)?;
        {
            let mut state = runtime::lock(&self.shared.inner);
            state.installed = Some(record.clone());
            runtime::persist_locked(&self.shared, &mut state);
        }
        self.shared.changed.notify_all();
        self.shared.log.note(&format!(
            "installed ZeroClaw {} ({}) sha256={}",
            pin.version,
            pin.short_commit(),
            pin.sha256
        ));
        Ok(record)
    }

    pub fn start(&mut self) -> Result<StartReceipt, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        let busy = {
            let state = runtime::lock(&self.shared.inner);
            let has_child = runtime::lock(&self.shared.current).is_some();
            has_child
                || matches!(
                    state.daemon,
                    DaemonState::Ready
                        | DaemonState::Starting
                        | DaemonState::Restarting
                        | DaemonState::Stopping
                )
        };
        if busy {
            return Err(SupervisorError::AlreadyRunning);
        }
        {
            let mut state = runtime::lock(&self.shared.inner);
            state.request_start();
            runtime::persist_locked(&self.shared, &mut state);
        }
        self.shared.log.note("start requested");
        self.shared.changed.notify_all();
        runtime::spawn_child_locked(&self.shared, false)
    }

    pub fn stop(&mut self) -> Result<StopReceipt, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        lifecycle::stop_locked(&self.shared)
    }

    pub fn health_check(&mut self) -> Result<Duration, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        lifecycle::health_check_locked(&self.shared)
    }

    pub fn begin_run(&mut self, turn: PromptTurn) -> Result<RunRecord, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        lifecycle::begin_run_locked(&self.shared, turn)
    }

    pub fn update(&mut self, source: &Path, pin: &Pin) -> Result<UpdateReceipt, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        lifecycle::update_locked(&self.shared, source, pin)
    }

    pub fn status(&self) -> Status {
        let state = runtime::lock(&self.shared.inner);
        state.status(self.shared.log.path().to_path_buf())
    }

    pub fn log_path(&self) -> PathBuf {
        self.shared.log.path().to_path_buf()
    }

    pub fn log_tail(&self, lines: usize) -> Vec<String> {
        self.shared.log.tail(lines)
    }

    pub fn shutdown(&mut self) -> Result<(), SupervisorError> {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.changed.notify_all();
        self.stop().map(|_| ())
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.changed.notify_all();
        let _ = self.stop();
    }
}
