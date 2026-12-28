use std::path::PathBuf;

use crate::supervisor::install::InstalledRecord;
use crate::time::now_rfc3339;

use super::{DaemonState, Failure, FailureKind, IntendedState, RunRecord, RunState, Status};

pub(crate) struct ExitRecord {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub log_tail: Vec<String>,
}

pub(crate) struct ExitDecision {
    pub restart: bool,
}

pub(crate) struct Tracker {
    pub intended: IntendedState,
    pub daemon: DaemonState,
    pub pid: Option<u32>,
    pub failure: Option<Failure>,
    pub runs: Vec<RunRecord>,
    pub start_to_ready_ms: Option<u64>,
    pub last_restart_to_ready_ms: Option<u64>,
    pub restart_count: u32,
    pub max_restarts: u32,
    pub installed: Option<InstalledRecord>,
    pub state_error: Option<String>,
}

impl Tracker {
    pub fn new(max_restarts: u32, installed: Option<InstalledRecord>) -> Self {
        Self {
            intended: IntendedState::Stopped,
            daemon: DaemonState::Stopped,
            pid: None,
            failure: None,
            runs: Vec::new(),
            start_to_ready_ms: None,
            last_restart_to_ready_ms: None,
            restart_count: 0,
            max_restarts,
            installed,
            state_error: None,
        }
    }

    pub fn request_start(&mut self) {
        self.intended = IntendedState::Running;
        self.daemon = DaemonState::Starting;
        self.failure = None;
        self.start_to_ready_ms = None;
        self.last_restart_to_ready_ms = None;
        self.restart_count = 0;
    }

    pub fn mark_ready(&mut self, latency_ms: u64, restarted: bool) {
        self.daemon = DaemonState::Ready;
        self.start_to_ready_ms = Some(latency_ms);
        if restarted {
            self.last_restart_to_ready_ms = Some(latency_ms);
        }
    }

    pub fn fail(&mut self, kind: FailureKind, message: String, log_tail: Vec<String>) {
        self.daemon = DaemonState::Failed;
        self.pid = None;
        self.failure = Some(Failure {
            kind,
            message,
            log_tail,
            at: now_rfc3339(),
        });
    }

    pub fn request_stop(&mut self) {
        self.intended = IntendedState::Stopped;
        self.daemon = DaemonState::Stopping;
        self.failure = None;
        self.cancel_live_runs("stopped by user");
    }

    pub fn mark_stopped(&mut self) {
        self.intended = IntendedState::Stopped;
        self.daemon = DaemonState::Stopped;
        self.pid = None;
        self.failure = None;
        self.cancel_live_runs("stopped by user");
    }

    pub fn begin_run(&mut self, run_id: String) -> RunRecord {
        self.begin_run_with(run_id, false)
    }

    pub fn begin_private_run(&mut self, run_id: String) -> RunRecord {
        self.begin_run_with(run_id, true)
    }

    fn begin_run_with(&mut self, run_id: String, private: bool) -> RunRecord {
        let record = RunRecord {
            run_id,
            session_id: None,
            state: RunState::Starting,
            started_at: now_rfc3339(),
            ended_at: None,
            detail: None,
            private,
            opening: None,
        };
        self.runs.push(record.clone());
        record
    }

    pub fn run_opened(
        &mut self,
        index: usize,
        session_id: String,
        opening: crate::supervisor::SessionOpening,
    ) {
        if let Some(run) = self.runs.get_mut(index)
            && !run.state.is_terminal()
        {
            run.session_id = Some(session_id);
            run.opening = Some(opening);
            run.state = RunState::Running;
        }
    }

    pub fn run_failed(&mut self, index: usize, detail: String) {
        if let Some(run) = self.runs.get_mut(index)
            && !run.state.is_terminal()
        {
            run.state = RunState::Failed;
            run.ended_at = Some(now_rfc3339());
            run.detail = Some(detail);
        }
    }

    pub fn run_finished(&mut self, run_id: &str, state: RunState) {
        let Some(index) = self.runs.iter().position(|run| run.run_id == run_id) else {
            return;
        };
        if let Some(run) = self.runs.get_mut(index)
            && !run.state.is_terminal()
        {
            run.state = state;
            run.ended_at = Some(now_rfc3339());
        }
    }

    /// The newest run that has not ended. Several runs can be live at once,
    /// one per agent; this is the one status reports as `active_run`.
    pub fn active_run(&self) -> Option<&RunRecord> {
        self.runs.iter().rev().find(|run| !run.state.is_terminal())
    }

    pub fn live_runs(&self) -> impl Iterator<Item = &RunRecord> {
        self.runs.iter().filter(|run| !run.state.is_terminal())
    }

    pub fn health_failed(&mut self, message: String, log_tail: Vec<String>) -> bool {
        if self.daemon != DaemonState::Ready || self.intended != IntendedState::Running {
            return false;
        }
        self.failure = Some(Failure {
            kind: FailureKind::HealthCheckFailed,
            message,
            log_tail,
            at: now_rfc3339(),
        });
        self.finish_live_runs(RunState::Interrupted, "health check failed");
        if self.restart_count >= self.max_restarts {
            self.daemon = DaemonState::Failed;
            return false;
        }
        self.daemon = DaemonState::Restarting;
        true
    }

    pub fn record_exit(&mut self, exit: ExitRecord, allow_restart: bool) -> ExitDecision {
        self.pid = None;
        if self.intended == IntendedState::Stopped {
            self.mark_stopped();
            return ExitDecision { restart: false };
        }
        if self.daemon == DaemonState::Failed {
            return ExitDecision { restart: false };
        }
        let was_starting = self.daemon == DaemonState::Starting;
        let health_triggered = self.daemon == DaemonState::Restarting;
        if !health_triggered {
            self.failure = Some(Failure {
                kind: if was_starting {
                    FailureKind::HandshakeFailed
                } else {
                    FailureKind::UnexpectedExit
                },
                message: exit_message(&exit),
                log_tail: exit.log_tail,
                at: now_rfc3339(),
            });
        }
        self.finish_live_runs(RunState::Interrupted, "daemon exited unexpectedly");
        if was_starting || !allow_restart || self.restart_count >= self.max_restarts {
            self.daemon = DaemonState::Failed;
            return ExitDecision { restart: false };
        }
        self.restart_count += 1;
        self.daemon = DaemonState::Restarting;
        ExitDecision { restart: true }
    }

    pub fn status(&self, log_path: PathBuf) -> Status {
        Status {
            intended: self.intended,
            daemon: self.daemon,
            pid: self.pid,
            failure: self.failure.clone(),
            active_run: self.active_run().cloned(),
            runs: self.runs.clone(),
            start_to_ready_ms: self.start_to_ready_ms,
            last_restart_to_ready_ms: self.last_restart_to_ready_ms,
            restart_count: self.restart_count,
            log_path,
            installed: self.installed.clone(),
            state_error: self.state_error.clone(),
        }
    }

    fn cancel_live_runs(&mut self, detail: &str) {
        self.finish_live_runs(RunState::Cancelled, detail);
    }

    fn finish_live_runs(&mut self, state: RunState, detail: &str) {
        let ended_at = now_rfc3339();
        for run in self.runs.iter_mut().filter(|run| !run.state.is_terminal()) {
            run.state = state;
            run.ended_at = Some(ended_at.clone());
            run.detail = Some(detail.to_string());
        }
    }
}

fn exit_message(exit: &ExitRecord) -> String {
    if let Some(signal) = exit.signal {
        format!("daemon exited unexpectedly from signal {signal}")
    } else if let Some(code) = exit.code {
        format!("daemon exited unexpectedly with status {code}")
    } else {
        "daemon exited unexpectedly".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exit(code: Option<i32>, signal: Option<i32>) -> ExitRecord {
        ExitRecord {
            code,
            signal,
            log_tail: vec!["line".to_string()],
        }
    }

    #[test]
    fn intended_stop_produces_no_failure() {
        let mut tracker = Tracker::new(2, None);
        tracker.request_start();
        tracker.mark_ready(10, false);
        tracker.begin_run("run-1".to_string());
        tracker.request_stop();
        let decision = tracker.record_exit(exit(Some(0), None), true);
        assert!(!decision.restart);
        assert_eq!(tracker.daemon, DaemonState::Stopped);
        assert!(tracker.failure.is_none());
        assert_eq!(tracker.runs[0].state, RunState::Cancelled);
    }

    #[test]
    fn several_runs_can_be_live_and_all_end_on_exit() {
        let mut tracker = Tracker::new(2, None);
        tracker.request_start();
        tracker.mark_ready(10, false);
        tracker.begin_run("run-1".to_string());
        tracker.begin_run("run-2".to_string());
        assert_eq!(tracker.live_runs().count(), 2);
        tracker.run_finished("run-2", RunState::Completed);
        assert_eq!(
            tracker.active_run().map(|run| run.run_id.as_str()),
            Some("run-1")
        );
        tracker.begin_run("run-3".to_string());
        tracker.record_exit(exit(None, Some(9)), true);
        assert_eq!(tracker.live_runs().count(), 0);
        assert_eq!(tracker.runs[0].state, RunState::Interrupted);
        assert_eq!(tracker.runs[1].state, RunState::Completed);
        assert_eq!(tracker.runs[2].state, RunState::Interrupted);
    }

    #[test]
    fn unintended_exit_produces_failure_and_restart() {
        let mut tracker = Tracker::new(2, None);
        tracker.request_start();
        tracker.mark_ready(10, false);
        tracker.begin_run("run-1".to_string());
        let decision = tracker.record_exit(exit(None, Some(9)), true);
        assert!(decision.restart);
        assert_eq!(tracker.daemon, DaemonState::Restarting);
        assert_eq!(tracker.restart_count, 1);
        assert_eq!(
            tracker.failure.as_ref().map(|failure| failure.kind),
            Some(FailureKind::UnexpectedExit)
        );
        assert_eq!(tracker.runs[0].state, RunState::Interrupted);
    }

    #[test]
    fn restart_limit_becomes_a_failed_state() {
        let mut tracker = Tracker::new(0, None);
        tracker.request_start();
        tracker.mark_ready(10, false);
        let decision = tracker.record_exit(exit(Some(1), None), true);
        assert!(!decision.restart);
        assert_eq!(tracker.daemon, DaemonState::Failed);
    }

    #[test]
    fn startup_exit_is_not_ready() {
        let mut tracker = Tracker::new(2, None);
        tracker.request_start();
        let decision = tracker.record_exit(exit(Some(1), None), true);
        assert!(!decision.restart);
        assert_eq!(tracker.daemon, DaemonState::Failed);
        assert_eq!(
            tracker.failure.as_ref().map(|failure| failure.kind),
            Some(FailureKind::HandshakeFailed)
        );
    }

    #[test]
    fn health_failure_interrupts_the_run() {
        let mut tracker = Tracker::new(2, None);
        tracker.request_start();
        tracker.mark_ready(10, false);
        tracker.begin_run("run-1".to_string());
        assert!(tracker.health_failed("no answer".to_string(), vec![]));
        assert_eq!(tracker.daemon, DaemonState::Restarting);
        assert_eq!(tracker.runs[0].state, RunState::Interrupted);
        let decision = tracker.record_exit(exit(None, Some(9)), true);
        assert!(decision.restart);
        assert_eq!(
            tracker.failure.as_ref().map(|failure| failure.kind),
            Some(FailureKind::HealthCheckFailed)
        );
    }
}
