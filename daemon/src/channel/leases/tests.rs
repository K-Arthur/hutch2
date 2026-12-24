use std::io::ErrorKind;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A scratch folder that is removed when the test ends.
struct Scratch(PathBuf);

impl Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> Scratch {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "hutch-leases-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path).expect("temp dir");
    Scratch(path)
}

/// The daemon these tests run as.
const DAEMON: u32 = 7000;

fn lease(app_data: &Path, name: &str) -> PathBuf {
    lease_for(app_data, name, DAEMON)
}

fn lease_for(app_data: &Path, name: &str, daemon: u32) -> PathBuf {
    let dir = paths::state_dir(app_data).join(DIR);
    fs::create_dir_all(&dir).expect("lease dir");
    let file = dir.join(name);
    fs::write(&file, format!("{daemon}\n")).expect("lease");
    file
}

fn gone(pids: &'static [u32]) -> impl Fn(u32) -> Presence {
    move |pid| {
        if pids.contains(&pid) {
            Presence::Gone
        } else {
            Presence::Alive
        }
    }
}

#[test]
fn no_lease_folder_means_no_leases() {
    let dir = folder("none");
    assert_eq!(
        live(&dir, DAEMON, |_| Presence::Alive).expect("readable"),
        Vec::<u32>::new()
    );
}

#[test]
fn a_lease_whose_process_is_gone_is_removed_and_not_counted() {
    let dir = folder("gone");
    let here = lease(&dir, "100");
    let there = lease(&dir, "200");
    assert_eq!(
        live(&dir, DAEMON, gone(&[200])).expect("readable"),
        vec![100]
    );
    assert!(here.exists());
    assert!(!there.exists(), "a lease nobody holds is cleaned up");
}

#[test]
fn a_process_that_cannot_be_checked_counts_as_present() {
    let dir = folder("unknown");
    let file = lease(&dir, "300");
    assert_eq!(
        live(&dir, DAEMON, |_| Presence::Unknown).expect("readable"),
        vec![300]
    );
    assert!(file.exists(), "not proof of anything, so it is kept");
}

#[test]
fn names_that_are_not_pids_are_not_leases_and_are_left_alone() {
    let dir = folder("names");
    let note = lease(&dir, "README");
    let negative = lease(&dir, "-4");
    assert_eq!(
        live(&dir, DAEMON, |_| Presence::Gone).expect("readable"),
        Vec::<u32>::new()
    );
    assert!(note.exists() && negative.exists());
}

#[test]
fn a_folder_that_cannot_be_read_is_not_proof_that_nobody_is_there() {
    let dir = folder("unreadable");
    // A file where the folder should be: reading it as a folder is an error
    // other than "not found".
    let state = paths::state_dir(&dir);
    fs::create_dir_all(&state).expect("state dir");
    fs::write(state.join(DIR), "not a folder").expect("a file in its place");
    let error = live(&dir, DAEMON, |_| Presence::Gone).expect_err("it is not a folder");
    assert_ne!(error.kind(), ErrorKind::NotFound);
    assert!(
        wanted(&dir, DAEMON, Presence::Gone, |_| Presence::Gone),
        "stop only on proof: an unreadable folder keeps the daemon running"
    );
}

#[test]
fn the_daemon_runs_while_its_starter_or_any_lease_holder_is_there() {
    let dir = folder("wanted");
    assert!(
        wanted(&dir, DAEMON, Presence::Alive, |_| Presence::Alive),
        "starter"
    );
    assert!(
        wanted(&dir, DAEMON, Presence::Unknown, |_| Presence::Alive),
        "starter, unchecked"
    );
    assert!(
        !wanted(&dir, DAEMON, Presence::Gone, |_| Presence::Alive),
        "no starter and no lease: stop"
    );
    lease(&dir, "400");
    assert!(
        wanted(&dir, DAEMON, Presence::Gone, |_| Presence::Alive),
        "the starter has gone but a client still holds a lease"
    );
    assert!(
        !wanted(&dir, DAEMON, Presence::Gone, gone(&[400])),
        "and when that client is gone too, stop"
    );
}

#[test]
fn a_lease_written_for_another_daemon_is_not_counted() {
    // The client is still running, but the daemon it leased has stopped and this
    // is a new one: the lease says nothing about this daemon. It is left where it
    // is, because its writer is alive and may be replacing it this instant; the
    // writer replaces it when it attaches here, and nobody reads it as ours.
    let dir = folder("other-daemon");
    let stale = lease_for(&dir, "500", 6999);
    let ours = lease(&dir, "501");
    assert_eq!(
        live(&dir, DAEMON, |_| Presence::Alive).expect("readable"),
        vec![501]
    );
    assert!(stale.exists() && ours.exists());
}

#[test]
fn only_the_leases_of_dead_processes_are_removed() {
    let dir = folder("dead-owner");
    let stale = lease_for(&dir, "510", 6999);
    let ours = lease(&dir, "511");
    assert_eq!(
        live(&dir, DAEMON, gone(&[510, 511])).expect("readable"),
        Vec::<u32>::new()
    );
    assert!(
        !stale.exists() && !ours.exists(),
        "nobody can be writing these"
    );
}

#[test]
fn a_temporary_file_left_by_a_writer_that_died_is_swept() {
    let dir = folder("leftover");
    let left = lease(&dir, ".700.tmp");
    let busy = lease(&dir, ".701.tmp");
    let odd = lease(&dir, ".not-a-pid.tmp");
    assert_eq!(
        live(&dir, DAEMON, gone(&[700])).expect("readable"),
        Vec::<u32>::new()
    );
    assert!(!left.exists(), "its writer is gone");
    assert!(busy.exists(), "its writer may still be about to rename it");
    assert!(odd.exists(), "not ours to remove");
}

#[test]
fn leases_are_not_even_looked_at_while_the_starter_is_there() {
    let dir = folder("starter-there");
    lease(&dir, "520");
    assert!(wanted(&dir, DAEMON, Presence::Alive, |_| {
        panic!("a lease was checked while the starter is alive")
    }));
}

#[test]
fn a_file_that_does_not_say_which_daemon_is_left_alone_and_not_counted() {
    let dir = folder("unreadable-lease");
    let file = paths::state_dir(&dir).join(DIR).join("600");
    fs::create_dir_all(file.parent().expect("a folder")).expect("lease dir");
    fs::write(&file, "").expect("an empty file, as while it is being written");
    assert_eq!(
        live(&dir, DAEMON, |_| Presence::Alive).expect("readable"),
        Vec::<u32>::new()
    );
    assert!(file.exists(), "not ours to remove");
}
