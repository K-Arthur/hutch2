use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::pin::{Pin, PinError};
use super::state::DaemonState;

#[derive(Clone)]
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
    pub proxy_port: Option<u16>,
    pub credential_store: Option<Arc<dyn crate::provider::CredentialStore>>,
    pub http_transport: Option<Arc<dyn crate::provider::HttpTransport>>,
    pub push_credential_reference: Option<String>,
    pub coding_binary: Option<PathBuf>,
    pub coding_start_timeout: Duration,
    pub coding_turn_timeout: Duration,
    pub coding_teardown_timeout: Duration,
    /// The command ZeroClaw starts as its MCP server for Hutch's own tools
    /// (`<command> agent-bridge`). With none, the agent has no Hutch tools.
    pub bridge_command: Option<PathBuf>,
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
            proxy_port: None,
            credential_store: None,
            http_transport: None,
            push_credential_reference: None,
            coding_binary: None,
            coding_start_timeout: Duration::from_secs(15),
            coding_turn_timeout: Duration::from_secs(3_600),
            coding_teardown_timeout: Duration::from_secs(3),
            bridge_command: None,
        }
    }

    pub(super) fn validate(&self) -> Result<(), SupervisorError> {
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
        if self.coding_start_timeout.is_zero()
            || self.coding_turn_timeout.is_zero()
            || self.coding_teardown_timeout.is_zero()
        {
            return Err(SupervisorError::Config(
                "coding timeouts must be non-zero".to_string(),
            ));
        }
        Ok(())
    }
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
    Proxy {
        message: String,
    },
    Coding {
        message: String,
    },
    /// The agent cannot take a turn now: archived, already busy, or its
    /// workspace is missing. `code` is the problem code clients see.
    Agent {
        code: &'static str,
        message: String,
    },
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
            Self::Proxy { message } => formatter.write_str(message),
            Self::Coding { message } => formatter.write_str(message),
            Self::Agent { message, .. } => formatter.write_str(message),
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
