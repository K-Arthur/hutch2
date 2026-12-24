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

fn lease(app_data: &Path, name: &str) -> PathBuf {
    let dir = paths::state_dir(app_data).join(DIR);
    fs::create_dir_all(&dir).expect("lease dir");
    let file = dir.join(name);
    fs::write(&file, "x\n").expect("lease");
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
        live(&dir, |_| Presence::Alive).expect("readable"),
        Vec::<u32>::new()
    );
}

#[test]
fn a_lease_whose_process_is_gone_is_removed_and_not_counted() {
    let dir = folder("gone");
    let here = lease(&dir, "100");
    let there = lease(&dir, "200");
    assert_eq!(live(&dir, gone(&[200])).expect("readable"), vec![100]);
    assert!(here.exists());
    assert!(!there.exists(), "a lease nobody holds is cleaned up");
}

#[test]
fn a_process_that_cannot_be_checked_counts_as_present() {
    let dir = folder("unknown");
    let file = lease(&dir, "300");
    assert_eq!(
        live(&dir, |_| Presence::Unknown).expect("readable"),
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
        live(&dir, |_| Presence::Gone).expect("readable"),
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
    let error = live(&dir, |_| Presence::Gone).expect_err("it is not a folder");
    assert_ne!(error.kind(), ErrorKind::NotFound);
    assert!(
        wanted(&dir, Presence::Gone, |_| Presence::Gone),
        "stop only on proof: an unreadable folder keeps the daemon running"
    );
}

#[test]
fn the_daemon_runs_while_its_starter_or_any_lease_holder_is_there() {
    let dir = folder("wanted");
    assert!(
        wanted(&dir, Presence::Alive, |_| Presence::Alive),
        "starter"
    );
    assert!(
        wanted(&dir, Presence::Unknown, |_| Presence::Alive),
        "starter, unchecked"
    );
    assert!(
        !wanted(&dir, Presence::Gone, |_| Presence::Alive),
        "no starter and no lease: stop"
    );
    lease(&dir, "400");
    assert!(
        wanted(&dir, Presence::Gone, |_| Presence::Alive),
        "the starter has gone but a client still holds a lease"
    );
    assert!(
        !wanted(&dir, Presence::Gone, gone(&[400])),
        "and when that client is gone too, stop"
    );
}
