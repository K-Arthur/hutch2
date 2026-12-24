//! A daemon one client started can be used by others, checked with the real binary.
//!
//! A daemon started with `HUTCH_PARENT_PID` runs for the client that started it.
//! Other clients that attach to it write `<app-data>/state/leases/<pid>`. The
//! daemon must keep running while any of them is there, even after the client
//! that started it has gone, and stop when the last one is gone. A daemon started
//! with no parent is run by a person and is never stopped by leases.

#![cfg(unix)]

#[path = "support/mod.rs"]
mod support;

use std::io::{BufRead, BufReader};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use support::TestDir;

/// A process this test started. It is killed when the guard drops.
struct Proc(Child);

impl Deref for Proc {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for Proc {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A process that stands in for a client: it exists until it is killed.
fn client() -> Proc {
    Proc(
        Command::new("sleep")
            .arg("600")
            .spawn()
            .expect("start a stand-in client"),
    )
}

/// Kill a stand-in client and reap it, so that it is not in the process list at all.
fn end(client: &mut Proc) {
    client.kill().expect("kill the stand-in");
    client.wait().expect("reap the stand-in");
}

/// Start a daemon on `app_data`, run for `parent` (or for nobody), and wait until
/// it is listening.
fn daemon(app_data: &Path, parent: Option<u32>) -> Proc {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hutch-daemon"));
    command
        .args(["serve", "--port", "0", "--no-health", "--app-data"])
        .arg(app_data)
        .env_remove("HUTCH_CHANNEL_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    match parent {
        Some(pid) => command.env("HUTCH_PARENT_PID", pid.to_string()),
        None => command.env_remove("HUTCH_PARENT_PID"),
    };
    let mut child = Proc(command.spawn().expect("start hutch-daemon"));
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader.read_line(&mut line).expect("the listening line");
    assert!(line.contains("listening"), "not listening: {line:?}");
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    });
    child
}

fn lease_file(app_data: &Path, pid: u32) -> PathBuf {
    app_data.join("state").join("leases").join(pid.to_string())
}

/// What an attaching client writes to say it is using `daemon`: its own pid as the
/// name, and the daemon's pid inside, written whole so the daemon never reads half.
fn lease(app_data: &Path, client: u32, daemon: u32) {
    let file = lease_file(app_data, client);
    let folder = file.parent().expect("a folder");
    std::fs::create_dir_all(folder).expect("lease folder");
    let temporary = folder.join(format!(".{client}.tmp"));
    std::fs::write(&temporary, format!("{daemon}\n")).expect("write the lease");
    std::fs::rename(temporary, file).expect("publish the lease");
}

fn running(daemon: &mut Proc) -> bool {
    daemon.try_wait().expect("try_wait").is_none()
}

fn exits_within(daemon: &mut Proc, seconds: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        if !running(daemon) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Long enough for several one-second checks of the clients.
const SETTLE: Duration = Duration::from_millis(3500);

#[test]
fn a_lease_keeps_the_daemon_running_after_the_client_that_started_it_is_gone() {
    let dir = TestDir::new("shared-lease");
    let mut starter = client();
    let mut other = client();
    let mut daemon = daemon(&dir.app_data(), Some(starter.id()));
    lease(&dir.app_data(), other.id(), daemon.id());

    end(&mut starter);
    std::thread::sleep(SETTLE);
    assert!(
        running(&mut daemon),
        "the daemon stopped with the client that started it while another still uses it"
    );

    end(&mut other);
    assert!(
        exits_within(&mut daemon, 15),
        "the daemon did not stop when the last client was gone"
    );
    assert!(
        !lease_file(&dir.app_data(), other.id()).exists(),
        "a lease whose process is gone should have been removed"
    );
}

#[test]
fn a_daemon_nobody_leased_still_stops_with_the_client_that_started_it() {
    let dir = TestDir::new("shared-no-lease");
    let mut starter = client();
    let mut daemon = daemon(&dir.app_data(), Some(starter.id()));

    std::thread::sleep(Duration::from_millis(500));
    assert!(
        running(&mut daemon),
        "it stopped while its client was there"
    );
    end(&mut starter);
    assert!(
        exits_within(&mut daemon, 15),
        "the daemon outlived the only client that used it"
    );
}

#[test]
fn a_daemon_started_by_a_person_is_not_stopped_by_leases() {
    let dir = TestDir::new("shared-persistent");
    let mut visitor = client();
    let mut daemon = daemon(&dir.app_data(), None);
    lease(&dir.app_data(), visitor.id(), daemon.id());

    end(&mut visitor);
    std::thread::sleep(SETTLE);
    assert!(
        running(&mut daemon),
        "a daemon nobody's client started must run until it is stopped"
    );
}

#[test]
fn a_lease_written_for_another_daemon_does_not_keep_this_one_running() {
    let dir = TestDir::new("shared-other-daemon");
    let mut starter = client();
    let mut holder = client();
    let mut daemon = daemon(&dir.app_data(), Some(starter.id()));
    // The holder is alive, but its lease names a daemon that is not this one.
    lease(&dir.app_data(), holder.id(), daemon.id() + 1);

    end(&mut starter);
    assert!(
        exits_within(&mut daemon, 15),
        "a lease for another daemon kept this one running"
    );
    end(&mut holder);
}
