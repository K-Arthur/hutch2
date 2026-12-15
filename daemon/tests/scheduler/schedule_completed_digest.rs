use std::time::{SystemTime, UNIX_EPOCH};

use hutch_daemon::json::Json;

use crate::harness::{Harness, cron_schedule, response_json};
use crate::helpers::{cron_at, event_status, format_epoch, wait_run, write_digest_schedule};
use crate::support::STREAM_ACP;

#[test]
fn completed_run_digest_reports_actions_and_unknown_spend() {
    let harness = Harness::new("scheduler-completed-digest", STREAM_ACP, 60);
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let run_epoch = ((now_secs / 60) + 2) * 60;
    let digest_epoch = run_epoch + 60;
    harness.write_bot(
        "alpha",
        cron_schedule(
            &cron_at(run_epoch, "America/Vancouver"),
            "America/Vancouver",
        ),
        vec![],
        "run digest check",
    );
    write_digest_schedule(&harness, digest_epoch);
    let arm = harness.tick(&format_epoch(run_epoch - 1));
    assert_eq!(event_status(&arm, "schedule"), Some("armed"));
    let due = harness.tick(&format_epoch(run_epoch));
    assert_eq!(event_status(&due, "schedule"), Some("fired"));
    let detail = wait_run(&harness, "completed");
    assert_eq!(detail.run.state, "completed");
    let digest_tick = harness.tick(&format_epoch(digest_epoch));
    assert_eq!(event_status(&digest_tick, "digest"), Some("produced"));
    let (status, body) = harness.get("/v1/digest");
    assert_eq!(status, 200, "{body}");
    let digest = response_json(&body);
    let runs = digest.get("runs").and_then(Json::as_array).expect("runs");
    assert_eq!(runs.len(), 1);
    assert_completed_run(&runs[0], &detail.run.run_id);
    assert_unknown_spend(&harness, &digest, &detail.run.run_id);
}

fn assert_completed_run(run: &Json, run_id: &str) {
    assert_eq!(run.get("run_id").and_then(Json::as_str), Some(run_id));
    assert_eq!(run.get("state").and_then(Json::as_str), Some("completed"));
    assert_eq!(
        run.get("stop_reason").and_then(Json::as_str),
        Some("end_turn")
    );
    assert_eq!(
        run.get("content").and_then(Json::as_str),
        Some("Hello world")
    );
    let spent = run.get("spent").expect("spent");
    assert_eq!(spent.get("known").and_then(Json::as_bool), Some(false));
    assert_eq!(spent.get("amount_usd"), Some(&Json::Null));
    assert!(run.get("tool_calls").and_then(Json::as_array).is_some());
}

fn assert_unknown_spend(harness: &Harness, digest: &Json, run_id: &str) {
    let spend = digest.get("spend").expect("spend");
    assert_eq!(spend.get("known").and_then(Json::as_bool), Some(false));
    assert_eq!(spend.get("amount_usd"), Some(&Json::Null));
    let unknown = spend
        .get("unknown_runs")
        .and_then(Json::as_array)
        .expect("unknown_runs");
    assert!(unknown.iter().any(|item| item.as_str() == Some(run_id)));
    let records = digest
        .get("records")
        .and_then(Json::as_array)
        .expect("records");
    assert!(!records.is_empty());
    let stored = harness
        .open_store()
        .records()
        .expect("records")
        .into_iter()
        .rev()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:digest")
                && record.get("reason").and_then(Json::as_str) == Some("morning digest")
        })
        .expect("stored digest");
    assert_eq!(stored.get("raw"), Some(digest));
}
