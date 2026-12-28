//! A routine that comes due while its agent is answering waits for the
//! agent in its routine conversation and runs after the turn, instead of
//! being skipped.

use std::time::Duration;

use hutch_daemon::json::{self, Json};

use crate::harness::{Harness, cron_schedule};
use crate::helpers::{event_status, raw_text, scheduler_record};
use crate::support::wait_until;

const SESSIONS_ACP: &str = include_str!("../session_pool_support/fake_sessions.py");

#[test]
fn a_routine_due_during_a_turn_runs_after_it() {
    let harness = Harness::new("scheduler-queue", SESSIONS_ACP, 60);
    harness.write_bot(
        "alpha",
        cron_schedule("15 10 15 12 *", "America/Vancouver"),
        vec![],
        "check overnight inbox",
    );
    let armed = harness.tick("2026-12-15T16:00:00Z");
    assert_eq!(event_status(&armed, "schedule"), Some("armed"));
    let (status, body) = harness.post(
        "/v1/runs",
        Some("hold-run-0001"),
        r#"{"prompt":"HOLD","bot_id":"alpha"}"#,
    );
    assert_eq!(status, 201, "{body}");
    let held = json::parse(&body).expect("run json");
    let held_id = held
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    let due = harness.tick("2026-12-15T17:15:00Z");
    assert_eq!(event_status(&due, "schedule"), Some("queued"), "{due}");
    let queued = scheduler_record(&harness, "schedule queued");
    assert!(raw_text(&queued, "turn_id").is_some());
    let (status, body) = harness.post(&format!("/v1/runs/{held_id}/cancel"), None, "");
    assert_eq!(status, 202, "{body}");
    let ran = wait_until(Duration::from_secs(5), || {
        harness
            .open_store()
            .runs()
            .expect("runs")
            .iter()
            .any(|run| run.prompt == "check overnight inbox" && run.state == "completed")
    });
    assert!(ran, "the queued routine ran after the cancelled turn");
    let store = harness.open_store();
    let routine = store
        .conversation_by_key("routine:alpha")
        .expect("read")
        .expect("routine conversation");
    assert_eq!(routine.kind, "routine");
    assert_eq!(
        routine.message_count, 2,
        "the routine message and the agent's reply"
    );
}
