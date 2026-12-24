use serde_json::Value;

use super::*;
use crate::real_feed::mock;

fn body_of(seen: &(String, String)) -> Value {
    serde_json::from_str(&seen.1).expect("request body is JSON")
}

#[test]
fn reading_lists_earlier_versions_without_the_current_one() {
    let (client, server) = mock::serve(vec![(200, mock::snapshot("now", &["v-3", "v-2", "v-1"]))]);
    let doc = get_instructions(Some(&client), &mock::scratch("read")).expect("read");
    assert_eq!(doc["content"], "now");
    assert_eq!(doc["exists"], true);
    let ids: Vec<&str> = doc["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["v-2", "v-1"]);
    assert_eq!(
        server.join().unwrap()[0].0,
        "GET /v1/feed/instructions HTTP/1.1"
    );
}

#[test]
fn only_ten_earlier_versions_are_listed() {
    let ids: Vec<String> = (0..30).rev().map(|n| format!("v-{n:02}")).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (client, _server) = mock::serve(vec![(200, mock::snapshot("now", &refs))]);
    let doc = get_instructions(Some(&client), &mock::scratch("cap")).expect("read");
    assert_eq!(doc["versions"].as_array().unwrap().len(), EARLIER_SHOWN);
}

#[test]
fn a_daemon_error_is_reported_not_shown_as_an_empty_document() {
    let problem = r#"{"code":"feed_store_error","message":"store is broken","retryable":false}"#;
    let (client, _server) = mock::serve(vec![(500, problem.to_string())]);
    let error = get_instructions(Some(&client), &mock::scratch("err")).expect_err("must fail");
    assert!(error.contains("store is broken"), "{error}");
}

#[test]
fn every_call_says_so_when_the_daemon_is_not_connected() {
    let dir = mock::scratch("offline");
    for result in [
        get_instructions(None, &dir),
        save_instructions(None, "x", ""),
        restore_version(None, "v-1"),
    ] {
        assert!(result.expect_err("offline").contains("not connected"));
    }
}

#[test]
fn saving_puts_the_text_with_the_note_as_its_label() {
    let (client, server) = mock::serve(vec![(200, mock::snapshot("hello", &["v-2", "v-1"]))]);
    let saved =
        save_instructions(Some(&client), "hello", "  Updated in desktop editor ").expect("save");
    assert_eq!(saved["content"], "hello");
    let seen = server.join().unwrap();
    assert_eq!(seen[0].0, "PUT /v1/feed/instructions HTTP/1.1");
    assert_eq!(
        body_of(&seen[0]),
        serde_json::json!({"content": "hello", "label": "Updated in desktop editor"})
    );
}

#[test]
fn a_blank_note_sends_no_label_so_the_daemon_picks_its_default() {
    let (client, server) = mock::serve(vec![(200, mock::snapshot("hello", &["v-1"]))]);
    save_instructions(Some(&client), "hello", "   ").expect("save");
    assert_eq!(
        body_of(&server.join().unwrap()[0]),
        serde_json::json!({"content": "hello"})
    );
}

#[test]
fn restoring_posts_the_version_id_and_returns_the_new_current_text() {
    let (client, server) = mock::serve(vec![(
        200,
        mock::snapshot("old text", &["v-3", "v-2", "v-1"]),
    )]);
    let doc = restore_version(Some(&client), "v-1").expect("restore");
    assert_eq!(doc["content"], "old text");
    let seen = server.join().unwrap();
    assert_eq!(seen[0].0, "POST /v1/feed/instructions/restore HTTP/1.1");
    assert_eq!(body_of(&seen[0]), serde_json::json!({"version_id": "v-1"}));
}

#[test]
fn a_rejected_save_surfaces_the_daemons_reason() {
    let problem = r#"{"code":"invalid_instructions","message":"instructions are too long","retryable":false}"#;
    let (client, _server) = mock::serve(vec![(400, problem.to_string())]);
    let error = save_instructions(Some(&client), "x", "").expect_err("rejected");
    assert!(error.contains("too long"), "{error}");
}

fn write_legacy(dir: &std::path::Path, text: &str) {
    let path = legacy_path(dir);
    std::fs::create_dir_all(path.parent().unwrap()).expect("desktop dir");
    std::fs::write(path, text).expect("legacy file");
}

#[test]
fn the_earlier_desktop_file_is_imported_once_when_the_daemon_has_nothing() {
    let dir = mock::scratch("import");
    write_legacy(&dir, "Design jobs near me\n- Free meetups\n");
    let imported = mock::snapshot("Design jobs near me\n- Free meetups\n", &["v-1"]);
    let (client, server) = mock::serve(vec![(200, mock::empty()), (200, imported)]);
    let doc = get_instructions(Some(&client), &dir).expect("read");
    assert_eq!(doc["content"], "Design jobs near me\n- Free meetups\n");
    assert_eq!(doc["exists"], true);
    let seen = server.join().unwrap();
    assert_eq!(seen[1].0, "PUT /v1/feed/instructions HTTP/1.1");
    assert_eq!(
        body_of(&seen[1]),
        serde_json::json!({"content": "Design jobs near me\n- Free meetups\n", "label": IMPORT_LABEL})
    );
    assert!(
        legacy_path(&dir).exists(),
        "the earlier file is left in place"
    );
}

#[test]
fn the_earlier_file_is_ignored_once_the_daemon_has_instructions() {
    let dir = mock::scratch("no-reimport");
    write_legacy(&dir, "stale text from before");
    let (client, server) = mock::serve(vec![(200, mock::snapshot("current", &["v-1"]))]);
    let doc = get_instructions(Some(&client), &dir).expect("read");
    assert_eq!(doc["content"], "current");
    assert_eq!(server.join().unwrap().len(), 1, "no import request");
}

#[test]
fn a_blank_or_missing_earlier_file_is_not_imported() {
    for (name, text) in [("blank", Some("  \n")), ("missing", None)] {
        let dir = mock::scratch(name);
        if let Some(text) = text {
            write_legacy(&dir, text);
        }
        let (client, server) = mock::serve(vec![(200, mock::empty())]);
        let doc = get_instructions(Some(&client), &dir).expect("read");
        assert_eq!(doc["exists"], false, "{name}");
        assert_eq!(server.join().unwrap().len(), 1, "{name}: nothing to import");
    }
}

#[test]
fn an_earlier_file_the_daemon_rejects_still_opens_with_the_text_as_a_draft() {
    let dir = mock::scratch("too-long");
    write_legacy(&dir, "Design jobs near me\n");
    let problem = r#"{"code":"invalid_instructions","message":"instructions are too long","retryable":false}"#;
    let (client, server) = mock::serve(vec![(200, mock::empty()), (400, problem.to_string())]);
    let doc = get_instructions(Some(&client), &dir).expect("the editor must still open");
    assert_eq!(doc["exists"], false, "nothing was saved");
    assert_eq!(doc["content"], "", "the saved text is still empty");
    assert_eq!(
        doc["draft"], "Design jobs near me\n",
        "the old text is offered unsaved so it can be shortened"
    );
    let reason = doc["import_error"]
        .as_str()
        .expect("the failure is reported");
    assert!(reason.contains("not imported"), "{reason}");
    assert!(reason.contains("too long"), "{reason}");
    assert_eq!(server.join().unwrap().len(), 2);
    assert!(legacy_path(&dir).exists(), "the earlier file is left alone");
}

#[test]
fn an_earlier_file_that_cannot_be_read_is_reported_and_the_editor_still_opens() {
    let dir = mock::scratch("unreadable");
    // A directory where the file should be: reading it fails, but not as "missing".
    std::fs::create_dir_all(legacy_path(&dir)).expect("blocking directory");
    let (client, _server) = mock::serve(vec![(200, mock::empty())]);
    let doc = get_instructions(Some(&client), &dir).expect("the editor must still open");
    assert_eq!(doc["exists"], false);
    assert_eq!(doc["draft"], Value::Null, "there is no text to offer");
    let reason = doc["import_error"]
        .as_str()
        .expect("the failure is reported");
    assert!(reason.contains("cannot read"), "{reason}");
}

#[test]
fn a_clean_read_reports_no_import_problem() {
    let (client, _server) = mock::serve(vec![(200, mock::snapshot("now", &["v-1"]))]);
    let doc = get_instructions(Some(&client), &mock::scratch("clean")).expect("read");
    assert_eq!(doc["import_error"], Value::Null);
    assert_eq!(doc["draft"], Value::Null);
}
