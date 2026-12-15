use std::time::Duration;

use hutch_daemon::json::Json;
use hutch_daemon::store::RunDetail;

use crate::harness::{Harness, cron_schedule};
use crate::support::{self, STREAM_ACP};

#[test]
fn daemon_restart_catches_up_latest_missed_occurrence_and_reports_skips() {
    let mut harness = Harness::new("scheduler-restart", STREAM_ACP, 60);
    harness.write_bot(
        "alpha",
        cron_schedule("* * * * *", "America/Vancouver"),
        vec![],
        "minute job",
    );
    let armed = harness.tick("2026-12-15T10:00:30Z");
    assert_eq!(event_status(&armed), Some("armed"));
    assert!(harness.open_store().runs().expect("runs").is_empty());
    harness.restart();
    let due = harness.tick("2026-12-15T10:03:30Z");
    assert_eq!(event_status(&due), Some("fired"));
    let detail = wait_runs(&harness, 1);
    assert_catch_up(&detail);
    let fired = last_record(&harness, "schedule fired");
    assert_eq!(
        fired
            .get("raw")
            .and_then(|raw| raw.get("scheduled_for"))
            .and_then(Json::as_str),
        Some("2026-12-15T10:03:00Z")
    );
    assert_eq!(
        fired
            .get("raw")
            .and_then(|raw| raw.get("skipped_occurrences"))
            .and_then(Json::as_u64),
        Some(2)
    );
    let again = harness.tick("2026-12-15T10:03:30Z");
    assert_eq!(event_status(&again), None);
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
    let next = harness.tick("2026-12-15T10:04:00Z");
    assert_eq!(event_status(&next), Some("fired"));
    wait_runs(&harness, 2);
    let latest = last_record(&harness, "schedule fired");
    assert_eq!(
        latest
            .get("raw")
            .and_then(|raw| raw.get("scheduled_for"))
            .and_then(Json::as_str),
        Some("2026-12-15T10:04:00Z")
    );
    assert_eq!(
        latest
            .get("raw")
            .and_then(|raw| raw.get("skipped_occurrences"))
            .and_then(Json::as_u64),
        Some(0)
    );
}

fn event_status(tick: &Json) -> Option<&str> {
    tick.get("events")
        .and_then(Json::as_array)?
        .iter()
        .find(|event| event.get("kind").and_then(Json::as_str) == Some("schedule"))?
        .get("status")
        .and_then(Json::as_str)
}

fn wait_runs(harness: &Harness, count: usize) -> RunDetail {
    let complete = support::wait_until(Duration::from_secs(5), || {
        let runs = harness.open_store().runs().expect("runs");
        runs.len() >= count && runs.iter().all(|run| run.terminal)
    });
    assert!(complete, "runs did not complete");
    let store = harness.open_store();
    let run = store
        .runs()
        .expect("runs")
        .into_iter()
        .find(|run| run.state == "completed")
        .expect("completed run");
    store.run(&run.run_id).expect("detail").expect("detail")
}

fn assert_catch_up(detail: &RunDetail) {
    let record = detail
        .unmapped
        .iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:scheduler")
                && record.get("reason").and_then(Json::as_str) == Some("schedule run")
        })
        .expect("schedule run record");
    let raw = record.get("raw").expect("raw");
    assert_eq!(
        raw.get("scheduled_for").and_then(Json::as_str),
        Some("2026-12-15T10:03:00Z")
    );
    assert_eq!(
        raw.get("skipped_occurrences").and_then(Json::as_u64),
        Some(2)
    );
}

fn last_record(harness: &Harness, reason: &str) -> Json {
    harness
        .open_store()
        .records()
        .expect("records")
        .into_iter()
        .rfind(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:scheduler")
                && record.get("reason").and_then(Json::as_str) == Some(reason)
        })
        .expect("record")
}
