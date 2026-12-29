use serde_json::{Value, json};

use super::*;
use crate::daemon_mock as mock;

/// `GET /v1/routines` with no routine files.
const NO_FILES: &str = "[]";

fn cron() -> Value {
    json!({"kind": "cron", "expression": "0 9 * * 1-5", "timezone": "UTC"})
}

fn routine(paused: bool, schedule: Value) -> Value {
    json!({"id": "routine-1", "name": "Morning digest", "face": "hutch",
           "job_description": "Digest", "schedule": schedule, "triggers": [], "paused": paused})
}

fn assistant(id: &str, paused: bool) -> Value {
    json!({"id": id, "name": "Mail", "face": "mail", "schedule": cron(),
           "triggers": [{"kind": "webhook", "path": "/x"}], "paused": paused})
}

fn row<'a>(rows: &'a Value, id: &str) -> &'a Value {
    rows.as_array()
        .and_then(|items| items.iter().find(|item| item["id"] == id))
        .unwrap_or_else(|| panic!("no row {id} in {rows}"))
}

fn list_with(bots: Value, name: &str) -> Value {
    let (client, _server) = mock::serve(vec![(200, bots.to_string()), (200, NO_FILES.to_string())]);
    list_routines(Some(&client), &mock::scratch(name)).expect("routines")
}

fn body_of(seen: &(String, String)) -> Value {
    serde_json::from_str(&seen.1).expect("json body")
}

#[test]
fn a_routine_is_on_only_while_it_has_a_schedule_and_is_not_paused() {
    let rows = list_with(json!([routine(false, cron())]), "r-on");
    assert_eq!(row(&rows, "routine-1")["enabled"], true);
    assert_eq!(row(&rows, "routine-1")["status"], "Active");
    let rows = list_with(json!([routine(true, cron())]), "r-paused");
    assert_eq!(row(&rows, "routine-1")["enabled"], false);
    assert_eq!(row(&rows, "routine-1")["status"], "Paused");
    let rows = list_with(json!([routine(false, json!({"kind": "manual"}))]), "r-old");
    assert_eq!(
        row(&rows, "routine-1")["enabled"],
        false,
        "paused the old way"
    );
}

#[test]
fn an_assistants_schedule_and_triggers_follow_its_pause() {
    let rows = list_with(json!([assistant("mail", true)]), "a-paused");
    for id in ["bot-cron-mail", "bot-trigger-mail-0"] {
        assert_eq!(row(&rows, id)["enabled"], false, "{id}");
        assert_eq!(row(&rows, id)["status"], "Paused", "{id}");
        assert_eq!(row(&rows, id)["toggle_scope"], "assistant", "{id}");
    }
    let rows = list_with(json!([assistant("mail", false)]), "a-running");
    assert_eq!(row(&rows, "bot-cron-mail")["enabled"], true);
    assert_eq!(row(&rows, "bot-trigger-mail-0")["status"], "Active");
    assert_eq!(
        row(&rows, "bot-trigger-mail-0")["hook_path"],
        "/x",
        "a webhook row names its path"
    );
    assert_eq!(
        row(&rows, "bot-trigger-mail-0")["schedule"],
        "When something posts to /hooks/x"
    );
    let rows = list_with(json!([routine(false, cron())]), "r-scope");
    assert_eq!(row(&rows, "routine-1")["toggle_scope"], "routine");
}

#[test]
fn pausing_a_routine_sends_paused_and_leaves_its_schedule_alone() {
    let dir = mock::scratch("r-pause");
    let (client, server) = mock::serve(vec![
        (200, routine(true, cron()).to_string()),
        (200, json!([routine(true, cron())]).to_string()),
        (200, NO_FILES.to_string()),
    ]);
    let rows = toggle_routine(Some(&client), &dir, "routine-1", false).expect("pause");
    assert_eq!(row(&rows, "routine-1")["enabled"], false);
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("PATCH /v1/bots/routine-1 "),
        "{:?}",
        seen[0]
    );
    assert_eq!(body_of(&seen[0]), json!({"paused": true}));
}

#[test]
fn resuming_a_routine_paused_the_old_way_restores_its_schedule_too() {
    let dir = mock::scratch("r-legacy");
    std::fs::create_dir_all(dir.join("desktop")).expect("desktop dir");
    std::fs::write(
        dir.join("desktop/routine-meta.json"),
        r#"{"routine-1":{"cron":"0 9 * * 1-5","timezone":"UTC"}}"#,
    )
    .expect("meta");
    let manual = routine(false, json!({"kind": "manual"}));
    let (client, server) = mock::serve(vec![
        (200, json!([manual]).to_string()),
        (200, routine(false, cron()).to_string()),
        (200, json!([routine(false, cron())]).to_string()),
        (200, NO_FILES.to_string()),
    ]);
    let rows = toggle_routine(Some(&client), &dir, "routine-1", true).expect("resume");
    assert_eq!(row(&rows, "routine-1")["enabled"], true);
    let seen = server.join().expect("server");
    assert!(
        seen[1].0.starts_with("PATCH /v1/bots/routine-1 "),
        "{:?}",
        seen[1]
    );
    assert_eq!(
        body_of(&seen[1]),
        json!({"paused": false, "schedule": cron()})
    );
}

#[test]
fn resuming_a_routine_that_still_has_its_schedule_only_clears_the_pause() {
    let dir = mock::scratch("r-resume");
    let (client, server) = mock::serve(vec![
        (200, json!([routine(true, cron())]).to_string()),
        (200, routine(false, cron()).to_string()),
        (200, json!([routine(false, cron())]).to_string()),
        (200, NO_FILES.to_string()),
    ]);
    toggle_routine(Some(&client), &dir, "routine-1", true).expect("resume");
    let seen = server.join().expect("server");
    assert_eq!(body_of(&seen[1]), json!({"paused": false}));
}

#[test]
fn an_assistants_schedule_row_pauses_the_whole_assistant() {
    let dir = mock::scratch("a-toggle");
    let (client, server) = mock::serve(vec![
        (200, assistant("mail", true).to_string()),
        (200, json!([assistant("mail", true)]).to_string()),
        (200, NO_FILES.to_string()),
    ]);
    let rows = toggle_routine(Some(&client), &dir, "bot-cron-mail", false).expect("pause");
    assert_eq!(row(&rows, "bot-trigger-mail-0")["enabled"], false);
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("PATCH /v1/bots/mail "),
        "{:?}",
        seen[0]
    );
    assert_eq!(body_of(&seen[0]), json!({"paused": true}));
}

#[test]
fn a_trigger_row_for_an_assistant_with_a_dashed_id_targets_that_assistant() {
    let dir = mock::scratch("a-dashed");
    let (client, server) = mock::serve(vec![
        (200, assistant("mail-research", true).to_string()),
        (200, json!([assistant("mail-research", true)]).to_string()),
        (200, NO_FILES.to_string()),
    ]);
    toggle_routine(Some(&client), &dir, "bot-trigger-mail-research-2", false).expect("pause");
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("PATCH /v1/bots/mail-research "),
        "{:?}",
        seen[0]
    );
}

#[test]
fn a_row_that_cannot_be_paused_is_refused_and_a_refusal_is_returned() {
    let dir = mock::scratch("r-refuse");
    let (client, _server) = mock::serve(vec![]);
    let error = toggle_routine(Some(&client), &dir, "something-else", false).expect_err("refused");
    assert!(error.contains("something-else"), "{error}");
    let problem = json!({"code": "unknown_bot", "message": "unknown bot mail"});
    let (client, _server) = mock::serve(vec![(404, problem.to_string())]);
    let error = toggle_routine(Some(&client), &dir, "bot-cron-mail", false).expect_err("404");
    assert!(error.contains("unknown bot mail"), "{error}");
    let error = toggle_routine(None, &dir, "routine-1", false).expect_err("no engine");
    assert!(error.contains("engine"), "{error}");
}

#[test]
fn a_failed_read_while_resuming_is_not_reported_as_a_missing_routine() {
    let dir = mock::scratch("r-read-fails");
    let problem = json!({"code": "internal_error", "message": "daemon is restarting"});
    let (client, server) = mock::serve(vec![(503, problem.to_string())]);
    let error = toggle_routine(Some(&client), &dir, "routine-1", true).expect_err("read failed");
    assert!(error.contains("daemon is restarting"), "{error}");
    assert!(!error.contains("Routine not found"), "{error}");
    assert_eq!(
        server.join().expect("server").len(),
        1,
        "no PATCH after a failed read"
    );
}

#[test]
fn a_routine_is_not_created_from_defaults_when_its_assistant_cannot_be_read() {
    let dir = mock::scratch("r-create-fails");
    let problem = json!({"code": "internal_error", "message": "daemon is restarting"});
    let (client, server) = mock::serve(vec![(503, problem.to_string())]);
    let payload =
        json!({"name": "Digest", "cron": "0 8 * * *", "assistant_id": "mail", "prompt": "Digest"});
    let error = create_routine(Some(&client), &dir, &payload).expect_err("read failed");
    assert!(error.contains("daemon is restarting"), "{error}");
    let seen = server.join().expect("server");
    assert_eq!(
        seen.len(),
        1,
        "nothing is created with the wrong tools and workspace"
    );
    assert!(seen[0].0.starts_with("GET /v1/bots"), "{:?}", seen[0]);
}

#[test]
fn the_routines_list_says_so_when_the_assistants_cannot_be_read() {
    let problem = json!({"code": "internal_error", "message": "daemon is restarting"});
    let (client, _server) = mock::serve(vec![(503, problem.to_string())]);
    let error = list_routines(Some(&client), &mock::scratch("r-list-fails"))
        .expect_err("an unreadable list is an error, not no routines");
    assert!(error.contains("daemon is restarting"), "{error}");
}

#[test]
fn a_toggle_that_was_made_is_not_reported_as_failed_when_the_refresh_fails() {
    let dir = mock::scratch("r-toggle-refresh-fails");
    let problem = json!({"code": "internal_error", "message": "bot list is locked"});
    let (client, _server) = mock::serve(vec![
        (200, routine(true, cron()).to_string()),
        (503, problem.to_string()),
    ]);
    let error = toggle_routine(Some(&client), &dir, "routine-1", false).expect_err("refresh fails");
    assert!(
        error.contains("was changed"),
        "the pause did happen: {error}"
    );
    assert!(error.contains("could not be refreshed"), "{error}");
}

#[test]
fn with_hutch_stopped_every_row_is_read_from_disk_and_marked_unchangeable() {
    let dir = mock::scratch("r-stopped");
    std::fs::create_dir_all(dir.join("routines")).expect("dir");
    std::fs::write(
        dir.join("routines/digest.json"),
        json!({"id": "digest", "name": "Digest", "agent": "mail", "enabled": true,
               "schedule": {"kind": "manual"}, "steps": []})
        .to_string(),
    )
    .expect("routine file");
    let rows = list_routines(None, &dir).expect("rows from disk");
    let rows = rows.as_array().expect("array");
    assert!(
        rows.iter().any(|row| row["id"] == "file:digest"),
        "{rows:?}"
    );
    assert!(
        rows.iter().all(|row| row["can_change"] == false),
        "{rows:?}"
    );
}
