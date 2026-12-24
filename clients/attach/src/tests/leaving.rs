use std::process::{Child, Command, Stdio};
use std::time::Duration;

use super::*;

fn sleeper() -> Child {
    Command::new("sleep")
        .arg("30")
        .stdout(Stdio::null())
        .spawn()
        .expect("a stand-in daemon")
}

/// Whether the process `pid` is still there. A child that was dropped without
/// being waited for is not reaped, but it is no longer running once killed.
fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn kill_pid(pid: u32) {
    let _ = Command::new("kill").arg(pid.to_string()).status();
}

fn record_file(dir: &Path) -> PathBuf {
    dir.join("state").join("daemon.json")
}

fn withdrawn_file(dir: &Path) -> PathBuf {
    dir.join("state").join("daemon.json.leaving")
}

fn reap(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn a_daemon_at_an_explicit_url_is_never_touched() {
    let dir = folder("explicit");
    let departure = Role::Explicit.depart_with(&dir, |_| panic!("not this client's business"));
    assert!(matches!(departure, Departure::Nothing));
}

#[test]
fn a_leased_daemon_gets_its_lease_back_and_is_left_running() {
    let dir = folder("leased");
    let daemon = sleeper();
    let pid = daemon.id();
    let lease = Lease::take(&dir, pid).expect("lease");
    let file = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    assert!(file.exists());
    let departure = Role::Leased(lease).depart_with(&dir, |_| panic!("it did not start this one"));
    assert!(matches!(departure, Departure::LetGo));
    assert!(!file.exists(), "the lease is given back");
    assert!(alive(pid), "and the daemon is not touched");
    reap(daemon);
}

#[test]
fn the_starter_withdraws_the_record_before_it_asks_who_else_is_there() {
    let dir = folder("withdraw");
    publish(&dir, &serving(41, 4321), Some("tok"));
    let daemon = sleeper();
    let pid = daemon.id();
    let mut asked = None;
    let departure = Role::Owner(daemon).depart_with(&dir, |daemon| {
        asked = Some(daemon);
        // A client that looks now must find no daemon to attach to: this is what
        // closes the gap between "nobody is using it" and "stopped".
        assert!(!record_file(&dir).exists(), "the record is still published");
        assert!(withdrawn_file(&dir).exists());
        assert_eq!(candidate(&dir), None);
        false
    });
    assert_eq!(asked, Some(pid), "it asks about its own daemon");
    let Departure::Stop { child, withdrawn } = departure else {
        panic!("nobody else is using it, so it is for this client to stop");
    };
    assert_eq!(child.id(), pid);
    assert!(
        withdrawn_file(&dir).exists(),
        "kept while the daemon is stopping"
    );
    let mut child = child;
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(withdrawn.finish(&mut child), None);
    assert!(
        !withdrawn_file(&dir).exists(),
        "and removed once the daemon is gone"
    );
    assert!(!record_file(&dir).exists());
}

#[test]
fn the_record_comes_back_if_the_daemon_did_not_stop() {
    let dir = folder("did-not-stop");
    publish(&dir, &serving(41, 4321), Some("tok"));
    let before = fs::read_to_string(record_file(&dir)).expect("record");
    let departure = Role::Owner(sleeper()).depart_with(&dir, |_| false);
    let Departure::Stop {
        mut child,
        withdrawn,
    } = departure
    else {
        panic!("nobody else is using it");
    };
    // The request failed or timed out and the daemon is still serving: without its
    // record nobody could find it again.
    let problem = withdrawn.finish(&mut child).expect("it says what happened");
    assert!(problem.contains("did not stop"), "{problem}");
    assert_eq!(
        fs::read_to_string(record_file(&dir)).expect("record"),
        before,
        "the daemon is still reachable"
    );
    assert!(!withdrawn_file(&dir).exists());
    reap(child);
}

#[test]
fn a_withdrawn_record_nobody_settled_is_put_back() {
    let dir = folder("unsettled");
    publish(&dir, &serving(41, 4321), Some("tok"));
    let Departure::Stop { child, withdrawn } = Role::Owner(sleeper()).depart_with(&dir, |_| false)
    else {
        panic!("nobody else is using it");
    };
    // A caller that panics or returns early has not said the daemon is gone.
    drop(withdrawn);
    assert!(record_file(&dir).exists());
    assert!(!withdrawn_file(&dir).exists());
    reap(child);
}

#[test]
fn the_record_comes_back_when_another_client_is_using_the_daemon() {
    let dir = folder("restore");
    publish(&dir, &serving(41, 4321), Some("tok"));
    let before = fs::read_to_string(record_file(&dir)).expect("record");
    let daemon = sleeper();
    let pid = daemon.id();
    let departure = Role::Owner(daemon).depart_with(&dir, |_| true);
    assert!(matches!(departure, Departure::Left(None)));
    assert_eq!(
        fs::read_to_string(record_file(&dir)).expect("record"),
        before
    );
    assert!(!withdrawn_file(&dir).exists());
    assert_eq!(candidate(&dir).map(|found| found.port), Some(4321));
    assert!(alive(pid), "someone else is using it");
    kill_pid(pid);
}

#[test]
fn with_no_record_to_withdraw_the_starter_still_asks() {
    let dir = folder("no-record");
    let departure = Role::Owner(sleeper()).depart_with(&dir, |_| false);
    let Departure::Stop {
        mut child,
        withdrawn,
    } = departure
    else {
        panic!("nobody is using it");
    };
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(withdrawn.finish(&mut child), None, "nothing to put back");
    let daemon = sleeper();
    let pid = daemon.id();
    let departure = Role::Owner(daemon).depart_with(&dir, |_| true);
    assert!(matches!(departure, Departure::Left(None)));
    assert!(alive(pid));
    kill_pid(pid);
}

#[test]
fn a_record_that_cannot_be_withdrawn_leaves_the_daemon_running() {
    let dir = folder("cannot-withdraw");
    publish(&dir, &serving(41, 4321), Some("tok"));
    // A folder that is not empty where the record would go, so the rename fails.
    fs::create_dir_all(withdrawn_file(&dir).join("x")).expect("blocker");
    let daemon = sleeper();
    let pid = daemon.id();
    let departure =
        Role::Owner(daemon).depart_with(&dir, |_| panic!("cannot tell, so it must not stop it"));
    match departure {
        Departure::Left(Some(problem)) => {
            assert!(problem.contains("set aside"), "{problem}");
        }
        other => panic!("cannot tell whether anyone attaches, and says so: {other:?}"),
    }
    assert!(record_file(&dir).exists(), "and the record is where it was");
    assert!(alive(pid));
    kill_pid(pid);
}

#[test]
fn a_connection_says_what_the_client_may_do_to_its_daemon() {
    let dir = folder("parts");
    publish(&dir, &serving(77, 4321), Some("secret"));
    let attached = connect(
        &dir,
        Duration::from_secs(5),
        |_, _| true,
        || panic!("started one"),
    )
    .expect("attached");
    let (port, token, role) = attached.into_parts();
    assert_eq!((port, token.as_str()), (4321, "secret"));
    assert!(matches!(role, Role::Leased(_)));
    drop(role);
    let started = super::connecting::started(&dir);
    let (port, token, role) = Connection::Started(started).into_parts();
    assert_eq!((port, token.as_str()), (4321, "tok"));
    let Role::Owner(child) = role else {
        panic!("it started this one");
    };
    reap(child);
}
