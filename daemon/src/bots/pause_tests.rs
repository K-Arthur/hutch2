use super::*;
use crate::bots::config::bots_dir;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-pause-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

#[test]
fn an_assistant_with_no_state_file_is_active() {
    let dir = scratch("none");
    let state = read(&dir, "mail").expect("read");
    assert!(!state.paused);
    assert_eq!(state.since(), None);
}

#[test]
fn pausing_records_when_and_resuming_clears_it() {
    let dir = scratch("toggle");
    let paused = set(&dir, "mail", true, "2026-12-23T10:00:00Z").expect("pause");
    assert!(paused.paused);
    assert_eq!(paused.since(), Some("2026-12-23T10:00:00Z"));
    assert_eq!(read(&dir, "mail").expect("read"), paused);
    let resumed = set(&dir, "mail", false, "2026-12-23T11:00:00Z").expect("resume");
    assert!(!resumed.paused);
    assert_eq!(resumed.since(), None);
    assert!(!read(&dir, "mail").expect("read").paused);
}

#[test]
fn pausing_twice_keeps_the_original_time() {
    let dir = scratch("twice");
    set(&dir, "mail", true, "2026-12-23T10:00:00Z").expect("pause");
    let again = set(&dir, "mail", true, "2026-12-23T12:00:00Z").expect("pause again");
    assert_eq!(again.since(), Some("2026-12-23T10:00:00Z"));
}

#[test]
fn read_for_reads_only_the_named_assistants() {
    let dir = scratch("all");
    set(&dir, "mail", true, "2026-12-23T10:00:00Z").expect("pause mail");
    set(&dir, "code", false, "2026-12-23T10:05:00Z").expect("resume code");
    set(&dir, "gone", true, "2026-12-23T10:06:00Z").expect("pause gone");
    let ids = ["mail".to_string(), "code".to_string(), "fresh".to_string()];
    let all = read_for(&dir, &ids);
    assert_eq!(all.len(), 3);
    assert!(all["mail"].paused);
    assert!(!all["code"].paused);
    assert!(!all["fresh"].paused, "no file means running");
    assert!(
        !all.contains_key("gone"),
        "an assistant not asked for is not read"
    );
}

#[test]
fn a_corrupt_state_file_is_an_error_that_names_only_the_file() {
    let dir = scratch("corrupt");
    std::fs::create_dir_all(state_dir(&dir)).expect("state dir");
    std::fs::write(state_dir(&dir).join("mail.json"), "this is not json").expect("write");
    let error = read(&dir, "mail").expect_err("corrupt file must not read as active");
    assert!(error.contains("mail.json"), "{error}");
    assert!(!error.contains(dir.to_string_lossy().as_ref()), "{error}");
    let ids = ["mail".to_string()];
    let unreadable = &read_for(&dir, &ids)["mail"];
    assert!(unreadable.paused, "the scheduler skips it, so it is held");
    assert_eq!(unreadable.since(), None);
}

#[test]
fn a_state_file_with_unknown_or_missing_fields_is_rejected() {
    let dir = scratch("fields");
    std::fs::create_dir_all(state_dir(&dir)).expect("state dir");
    let file = state_dir(&dir).join("mail.json");
    std::fs::write(
        &file,
        r#"{"paused":true,"changed_at":"2026-12-23T10:00:00Z","extra":1}"#,
    )
    .expect("write");
    assert!(read(&dir, "mail").is_err());
    std::fs::write(&file, r#"{"changed_at":"2026-12-23T10:00:00Z"}"#).expect("write");
    assert!(read(&dir, "mail").is_err());
}

#[test]
fn ids_that_could_escape_the_state_directory_are_refused() {
    let dir = scratch("ids");
    for id in ["../mail", "a/b", "", ".hidden"] {
        assert!(read(&dir, id).is_err(), "{id:?} must be refused");
        assert!(
            set(&dir, id, true, "2026-12-23T10:00:00Z").is_err(),
            "{id:?}"
        );
    }
    assert!(!bots_dir(&dir).exists());
}

#[test]
fn choosing_a_state_repairs_a_corrupt_file() {
    let dir = scratch("repair");
    std::fs::create_dir_all(state_dir(&dir)).expect("state dir");
    std::fs::write(state_dir(&dir).join("mail.json"), "this is not json").expect("write");
    assert!(read(&dir, "mail").is_err());
    let paused = set(&dir, "mail", true, "2026-12-23T10:00:00Z").expect("pause repairs");
    assert!(paused.paused);
    assert_eq!(read(&dir, "mail").expect("read"), paused);
}
