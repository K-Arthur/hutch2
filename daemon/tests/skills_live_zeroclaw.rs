//! Acceptance test against the real zeroclaw-skills repository on GitHub.
//! It needs the network, so it is ignored by default; run it with
//! `cargo test -p hutch-daemon --test skills_live_zeroclaw -- --ignored`.
//! The commits are pinned: c430f6e (sql-executor added) is not used,
//! f2a8a6d (web-researcher before its metadata change) and 20e92e0 (HEAD on
//! December 27, 2026) are.

#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use hutch_daemon::json::{self, Json};
use hutch_daemon::skills::journal::Journal;
use hutch_daemon::skills::managed;

const REPO: &str = "https://github.com/zeroclaw-labs/zeroclaw-skills";
const OLD: &str = "f2a8a6d10a85313ae16ea231668d2c9d0dd09b91";
const NEW: &str = "20e92e0edb6f1fe24e4e116fdf00d7173f39c2a3";

fn call(port: u16, method: &str, path: &str, body: Json) -> (u16, Json) {
    let (status, text) = harness::call(port, method, path, None, &body.to_string());
    (status, json::parse(&text).unwrap_or(Json::Null))
}

fn field(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn stage(port: u16, commit: &str, folder: &str) -> Json {
    let body = json::parse(&format!(
        r#"{{"repo":"{REPO}","reference":"{commit}","folder":"{folder}"}}"#
    ))
    .unwrap();
    let (status, review) = call(port, "POST", "/v1/skills/install/stage", body);
    assert_eq!(status, 201, "{review}");
    review
}

fn commit(port: u16, review: &Json) -> Json {
    let path = format!("/v1/skills/install/{}/commit", field(review, "stage"));
    let body = Json::object(vec![("digest", Json::string(field(review, "digest")))]);
    let (status, done) = call(port, "POST", &path, body);
    assert_eq!(status, 200, "{done}");
    done
}

#[test]
#[ignore = "needs the network"]
fn install_update_roll_back_recover_and_remove_from_zeroclaw_skills() {
    let h = harness::Harness::new("skills-live", "shell", &Json::object(vec![]), "echo hi", 60);
    let port = h.port;
    let body = json::parse(&format!(r#"{{"repo":"{REPO}","reference":"{NEW}"}}"#)).unwrap();
    let (status, catalog) = call(port, "POST", "/v1/skills/catalog", body);
    assert_eq!(status, 200, "{catalog}");
    let listed = catalog.to_string();
    assert!(
        listed.contains("\"folder\":\"skills/sql-executor\""),
        "{listed}"
    );
    assert!(
        !listed.contains("\"description\":\">-\""),
        "folded descriptions are read"
    );

    let sql = stage(port, NEW, "skills/sql-executor");
    assert!(
        sql.to_string()
            .contains("\"requested_permissions\":[\"shell_exec\"]"),
        "{sql}"
    );

    let first = stage(port, OLD, "skills/web-researcher");
    assert_eq!(field(&first, "action"), "install");
    let installed = commit(port, &first);
    assert_eq!(
        installed.get("enabled").and_then(Json::as_bool),
        Some(false)
    );

    let update = stage(port, NEW, "skills/web-researcher");
    assert_eq!(field(&update, "action"), "update");
    assert!(
        update
            .get("diff")
            .and_then(Json::as_array)
            .is_some_and(|d| !d.is_empty()),
        "{update}"
    );
    commit(port, &update);
    let (_, back) = call(
        port,
        "POST",
        "/v1/skills/web-researcher/rollback",
        Json::Null,
    );
    assert_eq!(field(&back, "commit"), OLD, "{back}");

    crash_after_first_move_then_undo(port, h.app_data());

    let (status, removed) = call(port, "DELETE", "/v1/skills/web-researcher", Json::Null);
    assert_eq!(status, 200, "{removed}");
    let (_, managed) = call(port, "GET", "/v1/skills/managed", Json::Null);
    assert_eq!(managed.to_string(), "[]");
}

/// The state a crash leaves after the first rename of an update: the live
/// folder already moved to the versions area, the staged one not yet moved
/// in, the journal at step 1.
fn crash_after_first_move_then_undo(port: u16, app: &std::path::Path) {
    let update = stage(port, NEW, "skills/web-researcher");
    let entry = managed::load(app).unwrap()["web-researcher"].clone();
    let live = app.join("skills/web-researcher");
    let parked = managed::version_dir(app, "web-researcher", "crash-test");
    let staged = managed::stage_dir(app, &field(&update, "stage")).join("files/web-researcher");
    std::fs::create_dir_all(parked.parent().unwrap()).unwrap();
    std::fs::rename(&live, &parked).unwrap();
    let journal = Journal {
        op: "crash1".into(),
        kind: "update".into(),
        id: "web-researcher".into(),
        moves: vec![(live.clone(), parked), (staged, live.clone())],
        done: 1,
        record: Some(entry),
    };
    journal.save(app).unwrap();
    let (status, refused) = call(
        port,
        "POST",
        "/v1/skills/web-researcher/rollback",
        Json::Null,
    );
    assert_eq!(
        (status, field(&refused, "code")),
        (409, "recovery_needed".to_string())
    );
    let (_, pending) = call(port, "GET", "/v1/skills/recovery", Json::Null);
    assert!(
        pending.to_string().contains("\"moves_done\":1"),
        "{pending}"
    );
    let undo = Json::object(vec![("action", Json::string("undo"))]);
    let (status, _) = call(port, "POST", "/v1/skills/recovery/crash1", undo);
    assert_eq!(status, 200);
    assert!(live.join("SKILL.md").is_file(), "the live folder is back");
}
