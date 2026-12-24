#[path = "support/mod.rs"]
mod support;

use std::time::Duration;

use hutch_daemon::supervisor::{DaemonState, FailureKind, PromptTurn, Supervisor};
use support::{FAKE_ACP, TestDir, config, kill_child, pin_for, wait_until, write_fake};

#[test]
fn a_failed_engine_records_the_kill_and_recovers_when_restarted() {
    let dir = TestDir::new("restart-recovery");
    let fake = write_fake(dir.path(), "ok-acp", FAKE_ACP);
    let pin = pin_for(&fake, "0.9.0", "fake");
    let mut settings = config(dir.app_data(), Some(fake), pin, Duration::from_secs(2));
    settings.max_restarts = 0;
    let mut supervisor = Supervisor::new(settings).expect("supervisor");
    supervisor.start().expect("start");
    let first = supervisor
        .begin_run(PromptTurn::new("kill recovery test"))
        .expect("run");
    let first_pid = supervisor.status().pid.expect("pid");

    kill_child(first_pid);

    assert!(
        wait_until(Duration::from_secs(3), || {
            supervisor.status().daemon == DaemonState::Failed
        }),
        "a killed engine with no restart budget must surface failed: {:?}",
        supervisor.status()
    );
    let status = supervisor.status();
    let failure = status.failure.expect("failure reason is kept");
    assert_eq!(failure.kind, FailureKind::UnexpectedExit);
    assert!(failure.message.contains("signal 9"), "{}", failure.message);
    let run = status
        .runs
        .iter()
        .find(|run| run.run_id == first.run_id)
        .expect("run");
    assert_eq!(run.state, hutch_daemon::supervisor::RunState::Interrupted);

    supervisor.start().expect("restart from failed");
    let restarted = supervisor.status();
    assert_eq!(restarted.daemon, DaemonState::Ready);
    assert!(restarted.failure.is_none(), "{:?}", restarted.failure);
    assert!(restarted.pid.is_some_and(|pid| pid != first_pid));
    supervisor.stop().expect("stop");
}
