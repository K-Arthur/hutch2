use std::fs;
use std::path::PathBuf;

use super::*;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("hutch-feed-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch dir");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_unused_store_loads_as_empty() {
    let scratch = Scratch::new("empty");
    let snapshot = load(&scratch.0).expect("load");
    assert!(!snapshot.exists());
    assert_eq!(snapshot.content(), "");
    assert_eq!(snapshot.updated_at(), None);
}

#[test]
fn rapid_saves_get_strictly_increasing_ids_and_newest_wins() {
    let scratch = Scratch::new("rapid");
    for n in 0..25 {
        save(&scratch.0, &format!("text {n}"), None).expect("save");
    }
    let snapshot = load(&scratch.0).expect("load");
    assert_eq!(snapshot.versions.len(), 25);
    assert_eq!(snapshot.content(), "text 24");
    let ids: Vec<&str> = snapshot.versions.iter().map(|v| v.id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    sorted.dedup();
    assert_eq!(ids, sorted, "ids must be unique and newest first");
}

#[test]
fn an_id_never_goes_backwards_when_the_clock_does() {
    let scratch = Scratch::new("clock");
    let dir = versions_dir(&scratch.0);
    fs::create_dir_all(&dir).expect("dir");
    let future = format!("{ID_PREFIX}{:013}", unix_millis() + 10_000_000);
    let record = Json::object(vec![
        ("id", Json::string(&future)),
        ("label", Json::string("from the future")),
        ("saved_at", Json::string("2099-01-01T00:00:00Z")),
        ("content", Json::string("first")),
    ]);
    fs::write(dir.join(format!("{future}.json")), record.to_string()).expect("seed");
    let (snapshot, changed) = save(&scratch.0, "second", None).expect("save");
    assert!(changed);
    assert_eq!(snapshot.content(), "second");
    assert!(snapshot.versions[0].id > snapshot.versions[1].id);
}

#[test]
fn a_corrupt_version_is_reported_not_skipped() {
    let scratch = Scratch::new("corrupt");
    save(&scratch.0, "good", None).expect("save");
    let dir = versions_dir(&scratch.0);
    fs::write(dir.join("v-0000000000001.json"), "this is not json").expect("corrupt");
    let error = load(&scratch.0).expect_err("corrupt file must fail the load");
    assert_eq!(error.code(), "feed_store_error");
    assert!(
        error.message().contains("v-0000000000001.json"),
        "{}",
        error.message()
    );
    assert!(
        !error
            .message()
            .contains(scratch.0.to_str().expect("utf8 path")),
        "the message must name the file, not leak the directory: {}",
        error.message()
    );
    assert!(
        save(&scratch.0, "more", None).is_err(),
        "must not write on top of a broken store"
    );
}

#[test]
fn a_version_missing_a_field_is_reported() {
    let scratch = Scratch::new("missing-field");
    let dir = versions_dir(&scratch.0);
    fs::create_dir_all(&dir).expect("dir");
    fs::write(
        dir.join("v-0000000000002.json"),
        r#"{"id":"v-0000000000002"}"#,
    )
    .expect("seed");
    let error = load(&scratch.0).expect_err("missing field");
    assert!(error.message().contains("label"), "{}", error.message());
}

#[test]
fn a_leftover_temp_file_from_a_crash_is_ignored() {
    let scratch = Scratch::new("tmpfile");
    save(&scratch.0, "kept", None).expect("save");
    let dir = versions_dir(&scratch.0);
    fs::write(dir.join(".v-0000000000009.tmp"), "half written").expect("tmp");
    let snapshot = load(&scratch.0).expect("temp files are not versions");
    assert_eq!(snapshot.versions.len(), 1);
    assert_eq!(snapshot.content(), "kept");
}

#[test]
fn saving_leaves_no_temp_file_behind() {
    let scratch = Scratch::new("clean");
    save(&scratch.0, "one", None).expect("save");
    let leftovers = fs::read_dir(versions_dir(&scratch.0))
        .expect("dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(leftovers, 0);
}

#[test]
fn restoring_the_current_text_is_not_a_change() {
    let scratch = Scratch::new("restore-current");
    save(&scratch.0, "only", Some("a")).expect("save");
    let id = load(&scratch.0).expect("load").versions[0].id.clone();
    let (snapshot, changed) = restore(&scratch.0, &id).expect("restore");
    assert!(!changed);
    assert_eq!(snapshot.versions.len(), 1);
}

#[test]
fn restore_labels_the_new_version_after_the_original_and_caps_it() {
    let scratch = Scratch::new("restore-label");
    let long = "L".repeat(MAX_LABEL_CHARS);
    save(&scratch.0, "old", Some(&long)).expect("save");
    save(&scratch.0, "new", None).expect("save");
    let old = load(&scratch.0).expect("load").versions[1].id.clone();
    let (snapshot, _) = restore(&scratch.0, &old).expect("restore");
    let label = &snapshot.versions[0].label;
    assert!(label.starts_with("Restored: "), "{label}");
    assert_eq!(label.chars().count(), MAX_LABEL_CHARS);
}

#[test]
fn text_that_is_multibyte_round_trips_exactly() {
    let scratch = Scratch::new("utf8");
    let text = "Tell me about café openings\n- 日本語 \"quotes\" and \\ backslashes\t(tab)";
    save(&scratch.0, text, Some("naïve label")).expect("save");
    let snapshot = load(&scratch.0).expect("load");
    assert_eq!(snapshot.content(), text);
    assert_eq!(snapshot.versions[0].label, "naïve label");
}

#[test]
fn the_size_limit_counts_bytes_not_characters() {
    let scratch = Scratch::new("bytes");
    let fits = "é".repeat(MAX_CONTENT_BYTES / 2);
    assert!(save(&scratch.0, &fits, None).is_ok());
    let over = "é".repeat(MAX_CONTENT_BYTES / 2 + 1);
    let error = save(&scratch.0, &over, None).expect_err("over the byte limit");
    assert_eq!(error.code(), "invalid_instructions");
}

#[test]
fn nul_bytes_are_refused() {
    let scratch = Scratch::new("nul");
    let error = save(&scratch.0, "a\0b", None).expect_err("NUL");
    assert_eq!(error.status(), 400);
}
