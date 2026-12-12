#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::time::Duration;

use hutch_daemon::json::Json;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{
    DaemonState, FailureKind, IntendedState, PromptTurn, RunState, Supervisor,
};

use support::{
    FAKE_ACP, ONE_INIT_ACP, SILENT_ACP, STDERR_ACP, TestDir, config, kill_child, pin_for,
    wait_until, write_fake,
};

#[test]
fn missing_binary_is_a_failure_never_running() {
    let dir = TestDir::new("missing");
    let missing = dir.path().join("does-not-exist");
    let pin = hutch_daemon::supervisor::Pin::zeroclaw_spike();
    let mut supervisor = Supervisor::new(config(
        dir.app_data(),
        Some(missing),
        pin,
        Duration::from_millis(300),
    ))
    .expect("supervisor");

    let error = supervisor.start().expect_err("start must fail");
    assert!(error.to_string().contains("missing"), "{error}");

    let status = supervisor.status();
    assert_eq!(status.daemon, DaemonState::Failed);
    assert_eq!(status.intended, IntendedState::Running);
    assert_eq!(
        status.failure.as_ref().map(|f| f.kind),
        Some(FailureKind::MissingBinary)
    );
    assert_eq!(status.pid, None);
}

#[test]
fn failed_handshake_is_not_ready() {
    let dir = TestDir::new("silent");
    let silent = write_fake(dir.path(), "silent-acp", SILENT_ACP);
    let pin = pin_for(&silent, "0.9.0", "silent");
    let mut supervisor = Supervisor::new(config(
        dir.app_data(),
        Some(silent),
        pin,
        Duration::from_millis(300),
    ))
    .expect("supervisor");

    let error = supervisor.start().expect_err("start must fail");
    assert!(error.to_string().contains("initialize"), "{error}");

    let status = supervisor.status();
    assert_eq!(status.daemon, DaemonState::Failed);
    assert_eq!(
        status.failure.as_ref().map(|f| f.kind),
        Some(FailureKind::HandshakeFailed)
    );
    assert_eq!(status.pid, None);
}

#[test]
fn startup_failure_keeps_the_last_log_lines() {
    let dir = TestDir::new("stderr");
    let fake = write_fake(dir.path(), "stderr-acp", STDERR_ACP);
    let pin = pin_for(&fake, "0.9.0", "fake");
    let mut supervisor = Supervisor::new(config(
        dir.app_data(),
        Some(fake),
        pin,
        Duration::from_millis(500),
    ))
    .expect("supervisor");

    let error = supervisor.start().expect_err("start must fail");
    assert!(error.to_string().contains("initialize"), "{error}");

    let status = supervisor.status();
    let failure = status.failure.expect("failure state");
    assert_eq!(failure.kind, FailureKind::HandshakeFailed);
    assert!(
        failure.log_tail.iter().any(|line| line.contains("boom")),
        "{:?}",
        failure.log_tail
    );
    supervisor.stop().expect("stop");
}

#[test]
fn failed_health_check_is_an_unintended_exit() {
    let dir = TestDir::new("health");
    let fake = write_fake(dir.path(), "one-init-acp", ONE_INIT_ACP);
    let pin = pin_for(&fake, "0.9.0", "fake");
    let mut settings = config(dir.app_data(), Some(fake), pin, Duration::from_secs(2));
    settings.health_interval = Duration::from_millis(100);
    settings.health_timeout = Duration::from_millis(100);
    settings.max_restarts = 0;
    let mut supervisor = Supervisor::new(settings).expect("supervisor");

    supervisor.start().expect("start");
    let failed = wait_until(Duration::from_secs(3), || {
        supervisor
            .status()
            .failure
            .as_ref()
            .map(|failure| failure.kind)
            == Some(FailureKind::HealthCheckFailed)
    });
    assert!(
        failed,
        "health failure was not recorded: {:?}",
        supervisor.status()
    );
    assert_eq!(supervisor.status().daemon, DaemonState::Failed);
    supervisor.stop().expect("stop");
    assert_eq!(supervisor.status().daemon, DaemonState::Stopped);
}

#[test]
fn intended_stop_is_clean() {
    let dir = TestDir::new("stop");
    let fake = write_fake(dir.path(), "ok-acp", FAKE_ACP);
    let pin = pin_for(&fake, "0.9.0", "fake");
    let mut supervisor = Supervisor::new(config(
        dir.app_data(),
        Some(fake),
        pin,
        Duration::from_secs(2),
    ))
    .expect("supervisor");

    supervisor.start().expect("start");
    assert_eq!(supervisor.status().daemon, DaemonState::Ready);
    let pid = supervisor.status().pid.expect("pid");

    supervisor.stop().expect("stop");
    let status = supervisor.status();
    assert_eq!(status.daemon, DaemonState::Stopped);
    assert_eq!(status.intended, IntendedState::Stopped);
    assert!(status.failure.is_none(), "{:?}", status.failure);
    assert_eq!(status.pid, None);
    assert!(!PathBuf::from(format!("/proc/{pid}")).exists());
}

#[test]
fn unintended_exit_interrupts_run_and_restarts() {
    let dir = TestDir::new("crash");
    let fake = write_fake(dir.path(), "ok-acp", FAKE_ACP);
    let pin = pin_for(&fake, "0.9.0", "fake");
    let mut supervisor = Supervisor::new(config(
        dir.app_data(),
        Some(fake),
        pin,
        Duration::from_secs(2),
    ))
    .expect("supervisor");
    supervisor.start().expect("start");
    let first = supervisor
        .begin_run(PromptTurn::new("crash test first turn"))
        .expect("first run");
    assert_eq!(first.state, RunState::Running);
    let first_session = first.session_id.clone().expect("session");
    let first_pid = supervisor.status().pid.expect("pid");

    kill_child(first_pid);

    let recovered = wait_until(Duration::from_secs(5), || {
        let status = supervisor.status();
        status.daemon == DaemonState::Ready
            && status.pid != Some(first_pid)
            && status.failure.as_ref().map(|f| f.kind) == Some(FailureKind::UnexpectedExit)
    });
    assert!(
        recovered,
        "supervisor did not restart: {:?}",
        supervisor.status()
    );
    let status = supervisor.status();
    let interrupted = status
        .runs
        .iter()
        .find(|run| run.run_id == first.run_id)
        .expect("first run recorded");
    assert_eq!(interrupted.state, RunState::Interrupted);
    assert_interrupted_in_store(&dir.app_data(), &first.run_id);

    let second = supervisor
        .begin_run(PromptTurn::new("crash test second turn"))
        .expect("second run");
    assert_eq!(second.state, RunState::Running);
    assert_ne!(second.session_id.as_deref(), Some(first_session.as_str()));

    supervisor.stop().expect("stop");
    let status = supervisor.status();
    assert_eq!(status.daemon, DaemonState::Stopped);
    let second = status
        .runs
        .iter()
        .find(|run| run.run_id == second.run_id)
        .expect("second run recorded");
    assert_eq!(second.state, RunState::Cancelled);
    assert!(status.failure.is_none(), "{:?}", status.failure);
    assert_cancelled_in_store(&dir.app_data(), &second.run_id);
}

fn assert_interrupted_in_store(app_data: &std::path::Path, run_id: &str) {
    let store = Store::open(hutch_daemon::supervisor::paths::transcript_path(app_data))
        .expect("open transcript store");
    let stored = store
        .runs()
        .expect("stored runs")
        .into_iter()
        .find(|run| run.run_id == run_id)
        .expect("interrupted run is in the store");
    assert_eq!(stored.state, "interrupted");
    assert!(stored.terminal);
    let detail = store
        .run(run_id)
        .expect("stored run detail")
        .expect("stored run");
    let ended = detail
        .events
        .iter()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some("run.ended"))
        .count();
    assert_eq!(ended, 1, "one terminal event for the interrupted run");
}

fn assert_cancelled_in_store(app_data: &std::path::Path, run_id: &str) {
    let store = Store::open(hutch_daemon::supervisor::paths::transcript_path(app_data))
        .expect("open transcript store");
    let stored = store
        .runs()
        .expect("stored runs")
        .into_iter()
        .find(|run| run.run_id == run_id)
        .expect("second run is in the store");
    assert_eq!(stored.state, "cancelled");
    assert!(stored.terminal);
}
