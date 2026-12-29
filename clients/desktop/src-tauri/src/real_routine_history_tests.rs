use serde_json::{Value, json};

use super::*;
use crate::daemon_mock as mock;

fn routine() -> Value {
    json!({"id": "grant-digest", "name": "Grant calls digest", "agent": "research",
           "retry": {"max_attempts": 3, "backoff_seconds": [30]}})
}

fn firings() -> Value {
    json!([
        {"firing": "f5", "scheduled_for": "2026-12-28T10:00:00Z", "manual": true, "run_status": "queued",
         "completion_status": "pending", "skip_reason": null, "retry_at": null, "attempts": []},
        {"firing": "f4", "scheduled_for": "2026-12-25T23:00:00Z", "manual": false, "run_status": "retrying",
         "completion_status": "pending", "retry_at": "2026-12-25T23:02:30Z",
         "attempts": [{"attempt": 2, "status": "failed", "code": "provider_timeout", "side_effects_possible": false}]},
        {"firing": "f3", "scheduled_for": "2026-12-18T23:00:00Z", "manual": false, "run_status": "failed",
         "completion_status": "failed",
         "attempts": [{"attempt": 3, "status": "failed", "code": "denied_outside_workspace", "side_effects_possible": false}]},
        {"firing": "f2", "scheduled_for": "2026-12-11T23:00:00Z", "manual": false, "run_status": "fired",
         "completion_status": "unknown",
         "attempts": [{"attempt": 1, "status": "completed", "side_effects_possible": true}]},
        {"firing": "f1", "scheduled_for": "2026-12-04T23:00:00Z", "manual": false, "run_status": "skipped",
         "completion_status": "none", "skip_reason": "paused", "attempts": []},
        {"firing": "f0", "scheduled_for": "2026-10-01T23:00:00Z", "manual": false, "run_status": "fired",
         "completion_status": "succeeded", "attempts": [{"attempt": 1, "status": "completed"}]}
    ])
}

fn now() -> i64 {
    // 2026-12-28T12:00:00Z
    1_798_459_200
}

#[test]
fn each_firing_says_when_who_started_it_what_came_of_it_and_which_attempt() {
    let (client, server) = mock::serve(vec![
        (200, routine().to_string()),
        (200, firings().to_string()),
    ]);
    let view = history_at(&client, "file:grant-digest", now()).expect("history");
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("GET /v1/routines/grant-digest "),
        "{:?}",
        seen[0]
    );
    assert!(
        seen[1]
            .0
            .starts_with("GET /v1/routines/grant-digest/runs?limit=100 "),
        "{:?}",
        seen[1]
    );
    let items = view["items"].as_array().expect("items");
    assert_eq!(items.len(), 6);
    assert_eq!(items[0]["started_by"], "You · Run now");
    assert_eq!(items[0]["result"]["run"], "Queued");
    assert_eq!(items[0]["attempt"], Value::Null);
    assert_eq!(items[1]["started_by"], "Schedule");
    assert_eq!(items[1]["attempt"], "2 of 3");
    assert_eq!(items[1]["note"], "provider_timeout");
    assert_eq!(items[2]["result"]["run"], "Failed");
    assert_eq!(items[2]["attempt"], "3 of 3");
    assert_eq!(items[3]["result"]["result"], "Result unknown");
    assert_eq!(items[3]["warn"], true);
    assert!(
        items[3]["note"]
            .as_str()
            .expect("note")
            .contains("will not try it again by itself")
    );
    assert_eq!(items[4]["note"], "skipped: paused");
    assert_eq!(
        items[0]["note"],
        Value::Null,
        "the attempt is not repeated as a note"
    );
}

#[test]
fn the_last_thirty_days_are_counted() {
    let (client, _server) = mock::serve(vec![
        (200, routine().to_string()),
        (200, firings().to_string()),
    ]);
    let view = history_at(&client, "file:grant-digest", now()).expect("history");
    let counts = &view["last_30_days"];
    assert_eq!(counts["runs"], 5, "{counts}");
    assert_eq!(counts["succeeded"], 0);
    assert_eq!(counts["failed"], 1);
    assert_eq!(counts["unknown"], 1);
    assert_eq!(counts["skipped"], 1);
}

#[test]
fn a_row_that_is_not_a_routine_file_sends_nothing() {
    let client = crate::channel::DaemonClient::new("http://127.0.0.1:9", "token");
    for bad in ["routine-1", "file:../x", "bot-cron-mail"] {
        assert!(history_at(&client, bad, now()).is_err(), "{bad}");
    }
}
