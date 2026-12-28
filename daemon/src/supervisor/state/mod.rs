use std::path::PathBuf;

mod encode;
mod tracker;

pub(crate) use tracker::{ExitRecord, Tracker};

use super::install::InstalledRecord;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntendedState {
    Running,
    Stopped,
}

impl IntendedState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Stopped => "stopped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DaemonState {
    Stopped,
    Starting,
    Ready,
    Stopping,
    Restarting,
    Failed,
}

impl DaemonState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Ready => "ready",
            Self::Stopping => "stopping",
            Self::Restarting => "restarting",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Starting,
    Running,
    Interrupted,
    Completed,
    Cancelled,
    Failed,
}

impl RunState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Interrupted => "interrupted",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Interrupted | Self::Completed | Self::Cancelled | Self::Failed
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    MissingBinary,
    HashMismatch,
    SpawnFailed,
    HandshakeFailed,
    UnexpectedExit,
    HealthCheckFailed,
    UpdateFailed,
    StopFailed,
}

impl FailureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MissingBinary => "missing_binary",
            Self::HashMismatch => "hash_mismatch",
            Self::SpawnFailed => "spawn_failed",
            Self::HandshakeFailed => "handshake_failed",
            Self::UnexpectedExit => "unexpected_exit",
            Self::HealthCheckFailed => "health_check_failed",
            Self::UpdateFailed => "update_failed",
            Self::StopFailed => "stop_failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub message: String,
    pub log_tail: Vec<String>,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRecord {
    pub run_id: String,
    pub session_id: Option<String>,
    pub state: RunState,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub detail: Option<String>,
    pub private: bool,
    /// How the run's session was opened, reused or reloaded.
    pub opening: Option<crate::supervisor::SessionOpening>,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub intended: IntendedState,
    pub daemon: DaemonState,
    pub pid: Option<u32>,
    pub failure: Option<Failure>,
    pub active_run: Option<RunRecord>,
    pub runs: Vec<RunRecord>,
    pub start_to_ready_ms: Option<u64>,
    pub last_restart_to_ready_ms: Option<u64>,
    pub restart_count: u32,
    pub log_path: PathBuf,
    pub installed: Option<InstalledRecord>,
    pub state_error: Option<String>,
}
