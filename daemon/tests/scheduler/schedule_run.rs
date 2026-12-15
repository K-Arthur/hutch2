use hutch_daemon::json::Json;
use hutch_daemon::store::RunDetail;

use crate::harness::{Harness, cron_schedule};
use crate::helpers::{event_status, raw_text, raw_u64, scheduler_record, wait_run};
use crate::support::STREAM_ACP;

#[test]
fn scheduled_run_executes_from_cron_and_records_the_schedule() {
    let harness = Harness::new("scheduler-complete", STREAM_ACP, 60);
    harness.write_bot(
        "alpha",
        cron_schedule("15 10 15 12 *", "America/Vancouver"),
        vec![],
        "check overnight inbox",
    );
    let armed = harness.tick("2026-12-15T16:00:00Z");
    assert_eq!(event_status(&armed, "schedule"), Some("armed"));
    assert!(harness.open_store().runs().expect("runs").is_empty());
    let due = harness.tick("2026-12-15T17:15:00Z");
    assert_eq!(event_status(&due, "schedule"), Some("fired"));
    let detail = wait_run(&harness, "completed");
    assert_scheduled_detail(&detail);
    let fired = scheduler_record(&harness, "schedule fired");
    assert_eq!(
        raw_text(&fired, "scheduled_for"),
        Some("2026-12-15T17:15:00Z")
    );
    assert_eq!(
        raw_text(&fired, "scheduled_for_local"),
        Some("2026-12-15T10:15:00")
    );
    assert_eq!(raw_text(&fired, "timezone"), Some("America/Vancouver"));
    assert_eq!(raw_u64(&fired, "skipped_occurrences"), Some(0));
    let quiet = harness.tick("2026-12-15T18:00:00Z");
    assert!(event_status(&quiet, "schedule").is_none());
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
    let digest_armed = scheduler_record(&harness, "digest armed");
    assert_eq!(raw_text(&digest_armed, "expression"), Some("0 7 * * *"));
    assert_eq!(
        raw_text(&digest_armed, "timezone"),
        Some("America/Vancouver")
    );
}

fn assert_scheduled_detail(detail: &RunDetail) {
    assert_eq!(detail.run.bot_id, "alpha");
    assert_eq!(detail.run.prompt, "check overnight inbox");
    let started = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
        .expect("run.started");
    assert_eq!(
        started
            .get("source")
            .and_then(|source| source.get("ref"))
            .and_then(Json::as_str),
        Some("schedule:alpha")
    );
    let schedule = detail
        .unmapped
        .iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:scheduler")
                && record.get("reason").and_then(Json::as_str) == Some("schedule run")
        })
        .expect("schedule run record");
    let raw = schedule.get("raw").expect("raw");
    assert_eq!(
        raw.get("scheduled_for_local").and_then(Json::as_str),
        Some("2026-12-15T10:15:00")
    );
    assert_eq!(
        raw.get("schedule")
            .and_then(|schedule| schedule.get("expression"))
            .and_then(Json::as_str),
        Some("15 10 15 12 *")
    );
}
