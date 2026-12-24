use std::fs;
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
        "hutch-attach-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(path.join("state")).expect("temp dir");
    Scratch(path)
}

fn publish(dir: &Path, record: &str, token: Option<&str>) {
    fs::write(dir.join("state").join("daemon.json"), record).expect("record");
    if let Some(token) = token {
        fs::write(
            dir.join("state").join("channel-token"),
            format!("{token}\n"),
        )
        .expect("token");
    }
}

fn serving(pid: u32, port: u16) -> String {
    format!(r#"{{"pid":{pid},"role":"serve","port":{port},"shareable":true}}"#)
}

#[test]
fn a_serving_daemon_on_the_shared_token_is_a_candidate() {
    let dir = folder("candidate");
    publish(&dir, &serving(41, 4321), Some("secret"));
    assert_eq!(
        candidate(&dir),
        Some(Candidate {
            pid: 41,
            port: 4321,
            token: "secret".to_string()
        })
    );
}

#[test]
fn what_is_not_an_attachable_daemon_is_not_a_candidate() {
    let dir = folder("not-candidate");
    let cases = [
        (
            r#"{"pid":41,"role":"serve","port":null,"shareable":true}"#,
            "still starting",
        ),
        (
            r#"{"pid":41,"role":"serve","port":4321,"shareable":false}"#,
            "private token",
        ),
        (
            r#"{"pid":41,"role":"probe","port":4321,"shareable":true}"#,
            "a probe",
        ),
        (r#"{"pid":41,"port":4321,"shareable":true}"#, "no role"),
        ("not json", "unreadable"),
    ];
    for (record, why) in cases {
        publish(&dir, record, Some("secret"));
        assert_eq!(candidate(&dir), None, "{why}");
    }
    publish(&dir, &serving(41, 4321), Some("  \n"));
    assert_eq!(candidate(&dir), None, "an empty token file");
    fs::remove_file(dir.join("state").join("daemon.json")).expect("remove");
    assert_eq!(candidate(&dir), None, "no record");
}

#[test]
fn a_lease_names_the_daemon_is_written_whole_and_goes_when_dropped() {
    let dir = folder("lease");
    let file = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    let lease = Lease::take(&dir, 555).expect("take");
    assert_eq!(fs::read_to_string(&file).expect("lease").trim(), "555");
    let names: Vec<String> = fs::read_dir(file.parent().expect("a folder"))
        .expect("folder")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec![std::process::id().to_string()],
        "no temporary file is left"
    );
    drop(lease);
    assert!(!file.exists());
}

#[test]
fn only_leases_of_other_processes_count_as_others() {
    let dir = folder("others");
    assert!(!others_attached(&dir, 1), "no folder");
    let _mine = Lease::take(&dir, 1).expect("take");
    assert!(!others_attached(&dir, 1), "only this process");
    let leases = dir.join("state").join("leases");
    fs::write(leases.join("notes"), "x").expect("a file that is not a lease");
    fs::write(leases.join(".9.tmp"), "1").expect("a temporary file");
    assert!(
        !others_attached(&dir, 1),
        "names that are not pids are not leases"
    );
    fs::write(leases.join((std::process::id() + 1).to_string()), "1").expect("another client");
    assert!(others_attached(&dir, 1));
}

#[test]
fn a_lease_that_names_another_daemon_or_none_is_not_another_client_of_this_one() {
    let dir = folder("other-daemon");
    let leases = dir.join("state").join("leases");
    fs::create_dir_all(&leases).expect("leases");
    let other = (std::process::id() + 1).to_string();
    fs::write(leases.join(&other), "2\n").expect("a lease for a daemon that is gone");
    assert!(!others_attached(&dir, 1), "it names daemon 2");
    fs::write(leases.join(&other), "").expect("an empty lease");
    assert!(!others_attached(&dir, 1), "it names none");
    fs::write(leases.join(&other), "1\n").expect("a lease for this daemon");
    assert!(others_attached(&dir, 1));
}

#[test]
fn a_second_lease_in_one_process_is_refused_until_the_first_is_dropped() {
    let dir = folder("two-leases");
    let first = Lease::take(&dir, 1).expect("take");
    let second = Lease::take(&dir, 2);
    assert!(
        second.is_err(),
        "its file would be the first one's, and dropping either removes it"
    );
    let file = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    assert_eq!(
        fs::read_to_string(&file).expect("lease").trim(),
        "1",
        "the first is untouched"
    );
    drop(first);
    let again = Lease::take(&dir, 2).expect("free again once dropped");
    assert_eq!(fs::read_to_string(&file).expect("lease").trim(), "2");
    drop(again);
}

#[test]
fn the_same_folder_spelled_another_way_is_still_the_same_folder() {
    let dir = folder("spelling");
    let first = Lease::take(&dir, 1).expect("take");
    let other_spelling = dir.join("state").join("..");
    assert!(
        Lease::take(&other_spelling, 2).is_err(),
        "the file is the same, so dropping either would remove it from the other"
    );
    drop(first);
}

#[test]
fn a_lease_that_cannot_be_written_leaves_nothing_behind() {
    let dir = folder("unwritable");
    let leases = dir.join("state").join("leases");
    // A folder where the lease file should go, so that the rename fails.
    fs::create_dir_all(leases.join(std::process::id().to_string())).expect("blocker");
    assert!(Lease::take(&dir, 1).is_err());
    let names: Vec<String> = fs::read_dir(&leases)
        .expect("leases")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec![std::process::id().to_string()],
        "no temporary file: {names:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_lease_that_goes_while_the_folder_is_being_read_is_not_a_client() {
    let dir = folder("vanished");
    let leases = dir.join("state").join("leases");
    fs::create_dir_all(&leases).expect("leases");
    // Listed, and gone by the time it is read.
    let name = (std::process::id() + 1).to_string();
    std::os::unix::fs::symlink(dir.join("nowhere"), leases.join(name)).expect("a dangling link");
    assert!(!others_attached(&dir, 1));
}

#[test]
fn a_lease_folder_that_cannot_be_read_counts_as_someone_there() {
    let dir = folder("unreadable");
    // A file where the folder should be.
    fs::write(dir.join("state").join("leases"), "x").expect("a file in its place");
    assert!(
        others_attached(&dir, 1),
        "do not take a daemon down on a guess"
    );
}

#[cfg(unix)]
mod connecting;
#[cfg(unix)]
mod leaving;
#[cfg(unix)]
mod starting;
