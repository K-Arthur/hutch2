use std::cell::Cell;
use std::ops::Deref;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A scratch folder that is removed when the test ends, so runs leave nothing in
/// a RAM-backed temp directory.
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
        "hutch-instance-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path).expect("temp dir");
    Scratch(path)
}

fn occupied(result: Result<Instance, Refusal>) -> Option<Info> {
    match result {
        Err(Refusal::Occupied(info)) => info,
        Err(other) => panic!("expected the folder to be occupied, got {other:?}"),
        Ok(_) => panic!("a second daemon took a folder that is held"),
    }
}

fn serving(port: u16, shareable: bool) -> Info {
    Info {
        pid: 10,
        role: Role::Serve,
        port: Some(port),
        shareable,
    }
}

#[test]
fn a_second_daemon_is_refused_while_the_first_holds_the_folder() {
    let dir = folder("refused");
    let _first = acquire(&dir, Role::Serve).expect("the first daemon takes the folder");
    let info = occupied(acquire(&dir, Role::Serve)).expect("the refusal says who holds it");
    assert_eq!(info.pid, std::process::id());
    assert_eq!(info.role, Role::Serve);
    assert_eq!(info.port, None, "not listening yet");
}

#[test]
fn a_refusal_names_the_port_once_the_holder_is_listening() {
    let dir = folder("named");
    let first = acquire(&dir, Role::Serve).expect("first");
    first.publish(41234, true).expect("publish");
    let info = occupied(acquire(&dir, Role::Serve)).expect("info");
    assert_eq!(info.port, Some(41234));
    assert!(info.shareable);
}

#[test]
fn a_probe_or_update_holding_the_folder_says_so() {
    let dir = folder("role");
    let _probe = acquire(&dir, Role::Probe).expect("probe");
    let info = occupied(acquire(&dir, Role::Update)).expect("info");
    assert_eq!(info.role, Role::Probe);
    assert_eq!(info.port, None, "a probe never listens");
}

#[test]
fn the_folder_is_free_again_when_the_holder_ends() {
    let dir = folder("released");
    let first = acquire(&dir, Role::Serve).expect("first");
    first.publish(41235, true).expect("publish");
    drop(first);
    assert_eq!(read_info(&dir), None, "its record goes with it");
    acquire(&dir, Role::Serve).expect("a new daemon can take a released folder");
}

#[test]
fn a_predecessor_does_not_remove_its_successors_record() {
    let dir = folder("successor");
    let first = acquire(&dir, Role::Serve).expect("first");
    // Someone else's record is in place by the time this one ends.
    let theirs = r#"{"pid":4294967294,"role":"serve","port":9,"shareable":false}"#;
    fs::write(paths::state_dir(&dir).join(INFO_FILE), theirs).expect("their record");
    drop(first);
    assert_eq!(read_info(&dir).map(|info| info.port), Some(Some(9)));
}

#[test]
fn a_record_left_by_a_dead_daemon_neither_blocks_nor_misleads() {
    let dir = folder("stale");
    let state = paths::state_dir(&dir);
    fs::create_dir_all(&state).expect("state dir");
    let stale = r#"{"pid":4294967294,"role":"serve","port":7,"shareable":true}"#;
    fs::write(state.join(INFO_FILE), stale).expect("stale record");
    let fresh = acquire(&dir, Role::Serve).expect("nobody holds the lock, so the folder is free");
    assert_eq!(
        read_info(&dir).map(|info| info.pid),
        Some(std::process::id())
    );
    drop(fresh);
}

#[cfg(target_os = "linux")]
#[test]
fn a_refusal_does_not_point_at_a_record_whose_process_is_gone() {
    let dir = folder("dead-record");
    let _holder = acquire(&dir, Role::Serve).expect("holder");
    // The holder has not rewritten the record yet, so a crashed daemon's is still there.
    let stale = r#"{"pid":4294967294,"role":"serve","port":7,"shareable":true}"#;
    fs::write(paths::state_dir(&dir).join(INFO_FILE), stale).expect("stale record");
    assert_eq!(occupied(acquire(&dir, Role::Serve)), None);
}

#[test]
fn different_folders_never_block_each_other() {
    let one = folder("one");
    let two = folder("two");
    let _a = acquire(&one, Role::Serve).expect("one");
    let _b = acquire(&two, Role::Serve).expect("two");
}

#[test]
fn a_folder_that_cannot_be_prepared_says_so_and_does_not_blame_file_locking() {
    let dir = folder("unpreparable");
    fs::write(
        paths::state_dir(&dir),
        "a file where the state folder belongs",
    )
    .expect("block it");
    let refusal = acquire(&dir, Role::Serve).err().expect("refused");
    let text = refusal.message(&dir, Role::Serve);
    assert!(matches!(refusal, Refusal::State(_)), "{refusal:?}");
    assert!(text.contains("cannot create"), "{text}");
    assert!(!text.contains("file locking"), "{text}");
}

#[test]
fn the_refusal_offers_attaching_only_to_a_daemon_that_can_be_shared() {
    let dir = folder("message");
    let text = occupied_message(&dir, Some(&serving(8787, true)), Role::Serve);
    assert!(text.contains("already serving"), "{text}");
    assert!(text.contains("pid 10, port 8787"), "{text}");
    assert!(
        text.contains("HUTCH_DAEMON_URL=http://127.0.0.1:8787"),
        "{text}"
    );
    assert!(
        text.contains("HUTCH_CHANNEL_TOKEN=\"$(cat \"") && text.contains("channel-token\")\""),
        "the apps read the token from HUTCH_CHANNEL_TOKEN, so say so: {text}"
    );

    let text = occupied_message(&dir, Some(&serving(8787, false)), Role::Serve);
    assert!(text.contains("cannot be shared"), "{text}");
    assert!(!text.contains("HUTCH_DAEMON_URL"), "{text}");

    // Nothing is known about the holder (no record, or its process is not visible
    // from here, as with another pid namespace), so neither answer is asserted.
    let unknown = occupied_message(&dir, None, Role::Serve);
    assert!(unknown.contains("already serving"), "{unknown}");
    assert!(unknown.contains("not recorded which daemon"), "{unknown}");
    assert!(unknown.contains("If you started it with"), "{unknown}");
    assert!(unknown.contains("section 5"), "{unknown}");
    assert!(!unknown.contains("so it cannot be shared"), "{unknown}");
}

#[test]
fn an_update_or_probe_is_told_to_stop_the_daemon_not_to_attach_to_it() {
    let dir = folder("update");
    for wanted in [Role::Update, Role::Probe] {
        let text = occupied_message(&dir, Some(&serving(8787, true)), wanted);
        assert!(
            text.contains(&format!("`hutch-daemon {}` did not run", wanted.name())),
            "{text}"
        );
        assert!(text.contains("Stop that daemon"), "{text}");
        assert!(
            !text.contains("HUTCH_DAEMON_URL"),
            "attaching does not help an update: {text}"
        );
        assert!(!text.contains("did not start"), "{text}");
    }
}

#[test]
fn a_holder_that_is_only_probing_is_not_described_as_starting() {
    let dir = folder("probing");
    let probing = Info {
        pid: 11,
        role: Role::Probe,
        port: None,
        shareable: false,
    };
    let text = occupied_message(&dir, Some(&probing), Role::Serve);
    assert!(text.contains("`hutch-daemon probe` (pid 11)"), "{text}");
    assert!(!text.contains("still starting"), "{text}");
    assert!(text.contains("Wait for it to finish"), "{text}");
}

#[test]
fn a_daemon_that_is_still_starting_is_not_called_unshareable() {
    let dir = folder("starting");
    // Between taking the lock and listening, a daemon has no port and has not said
    // whether its token is the shared one.
    let starting = Info {
        pid: 12,
        role: Role::Serve,
        port: None,
        shareable: false,
    };
    let text = occupied_message(&dir, Some(&starting), Role::Serve);
    assert!(text.contains("still starting"), "{text}");
    assert!(text.contains("Try again in a few seconds"), "{text}");
    assert!(!text.contains("cannot be shared"), "{text}");

    // Waiting does not help an update or a probe: it is refused for as long as
    // the daemon runs, so it is told to stop that daemon.
    for wanted in [Role::Update, Role::Probe] {
        let text = occupied_message(&dir, Some(&starting), wanted);
        assert!(text.contains("still starting"), "{text}");
        assert!(text.contains("Stop that daemon"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }
}

/// Checks, as it is dropped, whether the folder is still held.
struct ChecksOnDrop {
    dir: PathBuf,
    still_held: Rc<Cell<Option<bool>>>,
}

impl Drop for ChecksOnDrop {
    fn drop(&mut self) {
        let refused = matches!(acquire(&self.dir, Role::Serve), Err(Refusal::Occupied(_)));
        self.still_held.set(Some(refused));
    }
}

#[test]
fn the_folder_stays_held_until_what_it_guards_is_gone() {
    // A probe's supervisor stops its engine as it is dropped. The folder must
    // not be free to a new daemon while that engine is still shutting down.
    let dir = folder("held");
    let seen = Rc::new(Cell::new(None));
    let guard = ChecksOnDrop {
        dir: dir.to_path_buf(),
        still_held: Rc::clone(&seen),
    };
    let held = acquire(&dir, Role::Probe).expect("take it").guarding(guard);
    drop(held);
    assert_eq!(seen.get(), Some(true), "the folder was released first");
    acquire(&dir, Role::Serve).expect("and it is free afterwards");
}

#[test]
fn a_record_without_a_readable_role_is_not_guessed_at() {
    let dir = folder("no-role");
    let _holder = acquire(&dir, Role::Serve).expect("holder");
    // A record from another build: no role, or one this build does not know.
    for record in [
        format!(
            r#"{{"pid":{},"port":7,"shareable":true}}"#,
            std::process::id()
        ),
        format!(
            r#"{{"pid":{},"role":"restore","port":7,"shareable":true}}"#,
            std::process::id()
        ),
    ] {
        fs::write(paths::state_dir(&dir).join(INFO_FILE), record).expect("record");
        assert_eq!(occupied(acquire(&dir, Role::Serve)), None);
    }
}

#[test]
fn a_record_that_cannot_be_written_is_an_error_not_a_silent_gap() {
    let dir = folder("publish-fails");
    let held = acquire(&dir, Role::Serve).expect("holder");
    // The record's place is taken by a folder, so it cannot be replaced.
    let record = paths::state_dir(&dir).join(INFO_FILE);
    fs::remove_file(&record).expect("remove the record");
    fs::create_dir(&record).expect("a folder where the record goes");
    assert!(held.publish(8787, true).is_err());
}
