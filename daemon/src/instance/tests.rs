use super::*;

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hutch-instance-{name}-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    fs::create_dir_all(&path).expect("temp dir");
    path
}

fn occupied(result: Result<Instance, Refusal>) -> Option<Info> {
    match result {
        Err(Refusal::Occupied(info)) => info,
        Err(other) => panic!("expected the folder to be occupied, got {other:?}"),
        Ok(_) => panic!("a second daemon took a folder that is held"),
    }
}

#[test]
fn a_second_daemon_is_refused_while_the_first_holds_the_folder() {
    let dir = folder("refused");
    let _first = acquire(&dir).expect("the first daemon takes the folder");
    let info = occupied(acquire(&dir)).expect("the refusal says who holds it");
    assert_eq!(info.pid, std::process::id());
    assert_eq!(info.port, None, "not listening yet");
}

#[test]
fn a_refusal_names_the_port_once_the_holder_is_listening() {
    let dir = folder("named");
    let first = acquire(&dir).expect("first");
    first.publish(41234, true).expect("publish");
    let info = occupied(acquire(&dir)).expect("info");
    assert_eq!(info.port, Some(41234));
    assert!(info.shareable);
}

#[test]
fn the_folder_is_free_again_when_the_holder_ends() {
    let dir = folder("released");
    let first = acquire(&dir).expect("first");
    first.publish(41235, true).expect("publish");
    drop(first);
    assert_eq!(read_info(&dir), None, "its record goes with it");
    acquire(&dir).expect("a new daemon can take a released folder");
}

#[test]
fn a_predecessor_does_not_remove_its_successors_record() {
    let dir = folder("successor");
    let first = acquire(&dir).expect("first");
    // Someone else's record is in place by the time this one ends.
    let theirs = r#"{"pid":4294967294,"port":9,"shareable":false}"#;
    fs::write(paths::state_dir(&dir).join(INFO_FILE), theirs).expect("their record");
    drop(first);
    assert_eq!(read_info(&dir).map(|info| info.port), Some(Some(9)));
}

#[test]
fn a_record_left_by_a_dead_daemon_neither_blocks_nor_misleads() {
    let dir = folder("stale");
    let state = paths::state_dir(&dir);
    fs::create_dir_all(&state).expect("state dir");
    let stale = r#"{"pid":4294967294,"port":7,"shareable":true}"#;
    fs::write(state.join(INFO_FILE), stale).expect("stale record");
    let fresh = acquire(&dir).expect("nobody holds the lock, so the folder is free");
    assert_eq!(
        read_info(&dir).map(|info| info.pid),
        Some(std::process::id())
    );
    drop(fresh);
}

#[test]
fn different_folders_never_block_each_other() {
    let one = folder("one");
    let two = folder("two");
    let _a = acquire(&one).expect("one");
    let _b = acquire(&two).expect("two");
}

#[test]
fn the_refusal_offers_attaching_only_to_a_daemon_that_can_be_shared() {
    let dir = folder("message");
    let shareable = Info {
        pid: 10,
        port: Some(8787),
        shareable: true,
    };
    let text = occupied_message(&dir, Some(&shareable));
    assert!(text.contains("already serving"), "{text}");
    assert!(text.contains("pid 10, port 8787"), "{text}");
    assert!(
        text.contains("HUTCH_DAEMON_URL=http://127.0.0.1:8787"),
        "{text}"
    );
    assert!(text.contains("channel-token"), "{text}");

    let private = Info {
        shareable: false,
        ..shareable
    };
    let text = occupied_message(&dir, Some(&private));
    assert!(text.contains("cannot be shared"), "{text}");
    assert!(!text.contains("HUTCH_DAEMON_URL"), "{text}");

    let unknown = occupied_message(&dir, None);
    assert!(unknown.contains("already serving"), "{unknown}");
    assert!(unknown.contains("cannot be shared"), "{unknown}");
}
