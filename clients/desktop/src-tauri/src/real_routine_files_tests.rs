use serde_json::{Value, json};

use super::*;
use crate::daemon_mock as mock;

fn morning(enabled: bool) -> Value {
    json!({
        "id": "morning-brief", "name": "Morning brief", "agent": "mail", "enabled": enabled,
        "schedule": {"kind": "cron", "expression": "0 8 * * *", "timezone": "America/Edmonton"},
        "steps": [{"kind": "agent_turn", "instruction": "Brief me"}],
        "source": "routine", "editable": true,
        "next_fire_at": "2026-12-29T15:00:00Z",
        "last_firing": {
            "firing": "f1", "scheduled_for": "2026-12-28T15:00:00Z", "manual": false,
            "run_status": "fired", "completion_status": "succeeded",
            "skip_reason": null, "retry_at": null,
            "attempts": [{"attempt": 1, "status": "completed", "run_id": "run-1"}]
        }
    })
}

fn assistant_copy() -> Value {
    json!({"id": "assistant:mail", "name": "Mail", "agent": "mail", "enabled": true,
           "schedule": {"kind": "cron", "expression": "0 9 * * *", "timezone": "UTC"},
           "source": "assistant_schedule", "editable": false})
}

fn mail() -> Value {
    json!({"id": "mail", "name": "Mail", "face": "mail", "schedule": {"kind": "manual"}, "triggers": []})
}

fn rows_from(files: Value) -> Vec<Value> {
    let (client, _server) = mock::serve(vec![(200, files.to_string())]);
    file_rows(Some(&client), &mock::scratch("rf-list"), &[mail()]).expect("rows")
}

#[test]
fn routine_files_become_rows_and_assistant_copies_do_not() {
    let rows = rows_from(json!([morning(true), assistant_copy()]));
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    assert_eq!(row["id"], "file:morning-brief");
    assert_eq!(row["routine_id"], "morning-brief");
    assert_eq!(row["source"], "routine_file");
    assert_eq!(row["name"], "Morning brief");
    assert_eq!(row["assistant_id"], "mail");
    assert_eq!(row["assistant_name"], "Mail");
    assert_eq!(row["schedule"], "Every day at 08:00");
    assert_eq!(row["timezone"], "America/Edmonton");
    assert_eq!(row["next_fire_at"], "2026-12-29T15:00:00Z");
    assert_eq!(row["enabled"], true);
    assert_eq!(row["status"], "Active");
    assert_eq!(row["can_change"], true);
    assert_eq!(row["last_result"]["run"], "Ran");
    assert_eq!(row["last_result"]["result"], "Succeeded");
    assert_eq!(row["last_result"]["tone"], "ok");
    assert_eq!(row["last_result"]["at"], "2026-12-28T15:00:00Z");
}

#[test]
fn rows_and_when_words_include_triggers_and_step_counts() {
    let mut with_trigger = morning(true);
    with_trigger["triggers"] = json!([{"kind": "webhook", "path": "build/done"}]);
    with_trigger["steps"] = json!([
        {"kind": "agent_turn", "instruction": "Check"},
        {"kind": "wait", "seconds": 60},
        {"kind": "notify"}
    ]);
    let rows = rows_from(json!([with_trigger]));
    let row = &rows[0];
    assert_eq!(row["schedule"], "Every day at 08:00");
    assert_eq!(
        row["when"],
        "Every day at 08:00 · When a webhook calls /hooks/build/done"
    );
    assert_eq!(row["steps_count"], 3);
    assert_eq!(row["last_firing_id"], "f1");
    assert_eq!(
        when_words(
            &json!({"kind": "manual"}),
            &json!([{"kind": "watcher", "source_id": "inbox"}])
        ),
        "When watcher inbox sees a change"
    );
}

#[test]
fn waiting_and_skipped_completions_read_as_their_own_states() {
    let waiting = last_result(&json!({
        "run_status": "fired", "completion_status": "pending", "waiting_for_you": true,
        "approval_id": "ap-1",
        "steps": [{"label": "Ask", "status": "waiting_for_you", "approval_id": "ap-1"}]
    }))
    .expect("waiting");
    assert_eq!(waiting["run"], "Waiting for you");
    assert_eq!(waiting["tone"], "warn");
    let skipped = last_result(&json!({
        "run_status": "fired", "completion_status": "skipped", "skip_reason": null
    }))
    .expect("skipped");
    assert_eq!(skipped["run"], "Skipped");
    assert_eq!(skipped["tone"], "none");
    let running = last_result(&json!({
        "run_status": "fired", "completion_status": "pending",
        "steps": [{"label": "Ask", "status": "running"}]
    }))
    .expect("running");
    assert_eq!(running["run"], "Running");
    assert_eq!(running["detail"], "Ask");
}

#[test]
fn an_id_that_is_not_a_plain_routine_id_never_becomes_a_row() {
    let mut odd = morning(true);
    odd["id"] = json!("../../v1/bots");
    let rows = rows_from(json!([odd]));
    assert!(rows.is_empty(), "{rows:?}");
}

#[test]
fn schedules_read_in_words() {
    let cron =
        |expression: &str| json!({"kind": "cron", "expression": expression, "timezone": "UTC"});
    assert_eq!(schedule_words(&cron("0 8 * * *")), "Every day at 08:00");
    assert_eq!(schedule_words(&cron("30 9 * * 1-5")), "Weekdays at 09:30");
    assert_eq!(schedule_words(&cron("0 16 * * 5")), "Fridays at 16:00");
    assert_eq!(schedule_words(&cron("0 * * * *")), "Every hour");
    assert_eq!(schedule_words(&cron("*/5 1 2 * *")), "Cron */5 1 2 * *");
    assert_eq!(
        schedule_words(&json!({"kind": "every", "seconds": 900})),
        "Every 15 minutes"
    );
    assert_eq!(
        schedule_words(&json!({"kind": "every", "seconds": 7200})),
        "Every 2 hours"
    );
    assert_eq!(
        schedule_words(&json!({"kind": "every", "seconds": 86400})),
        "Every day"
    );
    assert_eq!(
        schedule_words(&json!({"kind": "every", "seconds": 45})),
        "Every 45 seconds"
    );
    assert_eq!(
        schedule_words(&json!({"kind": "at", "at": "2027-01-01T16:00:00Z"})),
        "Once, at 2027-01-01T16:00:00Z"
    );
    assert_eq!(
        schedule_words(&json!({"kind": "manual"})),
        "Only when you run it"
    );
}

#[test]
fn the_last_result_says_whether_it_ran_and_what_came_of_it() {
    let firing = |run: &str, completion: &str| {
        json!({"run_status": run, "completion_status": completion, "scheduled_for": "t",
               "attempts": [{"attempt": 2}], "skip_reason": "overlap", "retry_at": "r"})
    };
    let cases = [
        ("fired", "succeeded", "Ran", Some("Succeeded"), "ok"),
        ("fired", "failed", "Failed", None, "bad"),
        ("failed", "failed", "Failed", None, "bad"),
        ("fired", "unknown", "Ran", Some("Result unknown"), "warn"),
        (
            "interrupted",
            "unknown",
            "Interrupted",
            Some("Result unknown"),
            "warn",
        ),
        ("skipped", "none", "Skipped", None, "none"),
        ("retrying", "pending", "Retrying", None, "warn"),
        ("queued", "pending", "Queued", None, "none"),
        ("starting", "pending", "Starting", None, "none"),
    ];
    for (run, completion, word, result, tone) in cases {
        let summary = last_result(&firing(run, completion)).expect("summary");
        assert_eq!(summary["run"], word, "{run}/{completion}");
        assert_eq!(summary["result"], json!(result), "{run}/{completion}");
        assert_eq!(summary["tone"], tone, "{run}/{completion}");
    }
    let skipped = last_result(&firing("skipped", "none")).expect("summary");
    assert_eq!(skipped["detail"], "skipped: overlap");
    let retrying = last_result(&firing("retrying", "pending")).expect("summary");
    assert_eq!(retrying["detail"], "attempt 2");
    assert_eq!(retrying["retry_at"], "r");
    assert_eq!(skipped["retry_at"], Value::Null);
    assert!(last_result(&Value::Null).is_none());
}

#[test]
fn turning_a_routine_file_off_patches_only_its_enabled_flag() {
    let (client, server) = mock::serve(vec![(200, morning(false).to_string())]);
    toggle_file(&client, "file:morning-brief", false).expect("toggle");
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("PATCH /v1/routines/morning-brief "),
        "{:?}",
        seen[0]
    );
    assert_eq!(
        serde_json::from_str::<Value>(&seen[0].1).expect("body"),
        json!({"enabled": false})
    );
}

#[test]
fn run_now_posts_to_the_routine_and_a_bad_id_sends_nothing() {
    let (client, server) = mock::serve(vec![(202, json!({"firing": "f2"}).to_string())]);
    let answer = run_file(&client, "file:morning-brief").expect("run");
    assert_eq!(answer["firing"], "f2");
    let seen = server.join().expect("server");
    assert!(
        seen[0]
            .0
            .starts_with("POST /v1/routines/morning-brief/run "),
        "{:?}",
        seen[0]
    );
    let client = crate::channel::DaemonClient::new("http://127.0.0.1:9", "token");
    for bad in ["file:../x", "file:", "routine-1", "file:A"] {
        assert!(run_file(&client, bad).is_err(), "{bad}");
    }
    for bad in ["file:../x", "file:", "file:A"] {
        assert!(toggle_file(&client, bad, true).is_err(), "{bad}");
    }
    assert_eq!(
        toggle_file(&client, "routine-1", true),
        Ok(None),
        "an assistant row"
    );
}

#[test]
fn with_hutch_stopped_routine_files_are_read_from_disk_and_cannot_be_changed() {
    let dir = mock::scratch("rf-disk");
    std::fs::create_dir_all(dir.join("routines")).expect("dir");
    let mut file = morning(true);
    for derived in ["source", "editable", "next_fire_at", "last_firing"] {
        file.as_object_mut().expect("object").remove(derived);
    }
    std::fs::write(dir.join("routines/morning-brief.json"), file.to_string()).expect("write");
    std::fs::write(dir.join("routines/notes.txt"), "not a routine").expect("write");
    let rows = file_rows(None, &dir, &[mail()]).expect("rows");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["name"], "Morning brief");
    assert_eq!(rows[0]["can_change"], false);
    assert_eq!(rows[0]["next_fire_at"], Value::Null);
}
