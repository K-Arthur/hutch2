#[path = "support/mod.rs"]
mod support;

use std::time::Duration;

use hutch_daemon::supervisor::{DaemonState, Pin, Supervisor, install_binary, installed_record};

use support::{FAKE_ACP, SILENT_ACP, TestDir, config, pin_for, write_fake};

#[test]
fn update_hash_mismatch_leaves_the_running_daemon_alone() {
    let dir = TestDir::new("update-bad-hash");
    let fake = write_fake(dir.path(), "ok-acp", FAKE_ACP);
    let pin = pin_for(&fake, "0.9.0", "fake-a");
    let app_data = dir.app_data();
    install_binary(&app_data, &fake, &pin).expect("install");

    let mut supervisor = Supervisor::new(config(
        app_data.clone(),
        None,
        pin.clone(),
        Duration::from_secs(2),
    ))
    .expect("supervisor");
    supervisor.start().expect("start");
    let pid = supervisor.status().pid.expect("pid");

    let bad_size = std::fs::metadata(&fake).expect("metadata").len();
    let bad = Pin::new("0.9.1", "bad", bad_size, &"0".repeat(64)).expect("bad pin");
    let error = supervisor.update(&fake, &bad).expect_err("hash must fail");
    assert!(error.to_string().contains("sha256"), "{error}");

    let status = supervisor.status();
    assert_eq!(status.daemon, DaemonState::Ready);
    assert_eq!(status.pid, Some(pid));
    let record = installed_record(&app_data)
        .expect("record")
        .expect("installed");
    assert_eq!(record.active.sha256, pin.sha256);

    supervisor.stop().expect("stop");
    let _ = std::fs::remove_file(&fake);
}

#[test]
fn update_rolls_back_when_the_new_binary_never_answers() {
    let dir = TestDir::new("update-rollback");
    let fake = write_fake(dir.path(), "ok-acp", FAKE_ACP);
    let pin = pin_for(&fake, "0.9.0", "fake-a");
    let app_data = dir.app_data();
    install_binary(&app_data, &fake, &pin).expect("install");

    let mut supervisor = Supervisor::new(config(
        app_data.clone(),
        None,
        pin.clone(),
        Duration::from_millis(400),
    ))
    .expect("supervisor");
    supervisor.start().expect("start");
    let old_pid = supervisor.status().pid.expect("pid");

    let silent = write_fake(dir.path(), "silent-acp", SILENT_ACP);
    let silent_pin = pin_for(&silent, "0.9.1", "fake-b");
    let receipt = supervisor
        .update(&silent, &silent_pin)
        .expect("rollback should leave the supervisor healthy");

    assert!(receipt.rolled_back, "update should report the rollback");
    assert_eq!(receipt.active.sha256, pin.sha256);
    let status = supervisor.status();
    assert_eq!(status.daemon, DaemonState::Ready);
    assert_ne!(status.pid, Some(old_pid));
    let record = installed_record(&app_data)
        .expect("record")
        .expect("installed");
    assert_eq!(record.active.sha256, pin.sha256);

    supervisor.stop().expect("stop");
    let _ = std::fs::remove_file(&silent);
}
