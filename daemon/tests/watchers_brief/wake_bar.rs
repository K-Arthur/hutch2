use hutch_daemon::json::Json;

use crate::harness::{Harness, manual_schedule};
use crate::helpers::{
    count_type, records_with, store_records, wait_run_terminal, watch_source, write_watchers,
};
use crate::support::STREAM_ACP;

#[test]
fn below_bar_diff_wakes_nothing_and_above_bar_diff_wakes_through_the_trigger_path() {
    let mut harness = Harness::new("watchers-wake-bar", STREAM_ACP, 3_600);
    let watched = harness.app_data().join("watched");
    std::fs::create_dir_all(&watched).expect("watched dir");
    std::fs::write(watched.join("a.txt"), "one\n").expect("a");
    std::fs::write(watched.join("b.txt"), "one\n").expect("b");
    harness.write_bot("alpha", manual_schedule(), vec![], "handle watched changes");
    write_watchers(
        &harness,
        vec![watch_source("watched", "folder", &watched, "alpha", None)],
        60,
        2,
    );
    harness.tick("2026-12-15T18:00:00Z");
    let armed = records_with(&harness, "hutch:watcher", "watch armed");
    assert_eq!(armed.len(), 1);
    harness.restart();
    std::fs::write(watched.join("a.txt"), "two\n").expect("a change");
    harness.tick("2026-12-15T18:02:00Z");
    assert_below_bar(&harness);
    std::fs::write(watched.join("b.txt"), "two\n").expect("b change");
    std::fs::write(watched.join("c.txt"), "new\n").expect("c add");
    harness.tick("2026-12-15T18:04:00Z");
    assert_above_bar(&harness);
}

fn assert_below_bar(harness: &Harness) {
    let records = store_records(harness);
    let diffs = records_with(harness, "hutch:watcher", "watch diff");
    assert_eq!(diffs.len(), 1);
    let raw = diffs[0].get("raw").expect("raw");
    assert_eq!(raw.get("changed_count").and_then(Json::as_u64), Some(1));
    assert_eq!(
        raw.get("wake_required").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        raw.get("bar")
            .and_then(|bar| bar.get("min_changed_items"))
            .and_then(Json::as_u64),
        Some(2)
    );
    assert!(records_with(harness, "hutch:scheduler", "trigger attempt").is_empty());
    assert!(records_with(harness, "hutch:scheduler", "trigger fired").is_empty());
    assert_eq!(count_type(&records, "run.started"), 0);
    assert_eq!(count_type(&records, "budget.tick"), 0);
}

fn assert_above_bar(harness: &Harness) {
    let records = store_records(harness);
    let diffs = records_with(harness, "hutch:watcher", "watch diff");
    assert_eq!(diffs.len(), 2, "restart must preserve the snapshot");
    let raw = diffs[1].get("raw").expect("raw");
    assert_eq!(raw.get("changed_count").and_then(Json::as_u64), Some(2));
    assert_eq!(raw.get("wake_required").and_then(Json::as_bool), Some(true));
    let diff_id = raw.get("diff_id").and_then(Json::as_str).expect("diff id");
    let attempts = records_with(harness, "hutch:scheduler", "trigger attempt");
    assert_eq!(attempts.len(), 1);
    let attempt_raw = attempts[0].get("raw").expect("attempt raw");
    assert_eq!(
        attempt_raw.get("trigger_kind").and_then(Json::as_str),
        Some("watch")
    );
    assert_eq!(
        attempt_raw
            .get("event")
            .and_then(|event| event.get("diff_id"))
            .and_then(Json::as_str),
        Some(diff_id)
    );
    let fired = records_with(harness, "hutch:scheduler", "trigger fired");
    assert_eq!(fired.len(), 1);
    let fired_raw = fired[0].get("raw").expect("fired raw");
    assert_eq!(
        fired_raw.get("trigger_kind").and_then(Json::as_str),
        Some("watch")
    );
    let run_id = fired_raw
        .get("run_id")
        .and_then(Json::as_str)
        .expect("run id");
    let runs = wait_run_terminal(harness, 1);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].run.run_id, run_id);
    assert_eq!(runs[0].run.bot_id, "alpha");
    assert!(runs[0].run.prompt.contains("\"watcher_id\":\"watched\""));
    let started = runs[0]
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
        .expect("run.started");
    assert_eq!(
        started
            .get("source")
            .and_then(|source| source.get("ref"))
            .and_then(Json::as_str),
        Some("trigger:watch:alpha:watched")
    );
    assert_eq!(count_type(&records, "budget.tick"), 0);
    assert_eq!(count_type(&records, "run.started"), 1);
}
