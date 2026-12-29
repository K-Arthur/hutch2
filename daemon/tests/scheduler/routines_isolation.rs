//! Partial failure isolation and cancellation for routines.

use std::time::{Duration, Instant};

use hutch_daemon::json::Json;

use crate::harness::{Harness, cron_schedule, manual_schedule};
use crate::helpers::wait_run;
use crate::routines::{QUIET_ACP, at_schedule, create, field, firings, routine_body, settle};
use crate::support;

fn retry_policy() -> Json {
    Json::object(vec![
        ("max_attempts", Json::from(3u32)),
        ("backoff_seconds", Json::Array(vec![Json::from(30u32)])),
    ])
}

#[test]
fn a_routine_with_more_than_10000_missed_occurrences_catches_up_latest() {
    let harness = Harness::new("routine-missed", QUIET_ACP, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha's job");
    create(
        &harness,
        &routine_body("every-minute", cron_schedule("* * * * *", "UTC"), vec![]),
        "routine-missed-minute",
    );
    harness.tick("2030-01-01T10:00:10Z");
    let minute = settle(
        &harness,
        "every-minute",
        "2030-01-01T10:00:20Z",
        "succeeded",
    );
    assert_eq!(field(&minute, "run_status"), Some("fired"));
    assert_eq!(
        field(&minute, "scheduled_for"),
        Some("2030-01-01T10:00:00Z"),
        "only the latest missed occurrence fires"
    );
}

#[test]
#[ignore = "measurement: run with --ignored --nocapture"]
fn measure_routine_tick_and_dispatch_latency() {
    let harness = Harness::new("routine-perf", QUIET_ACP, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha's job");
    create(
        &harness,
        &routine_body("perf", at_schedule("2030-01-01T10:00:00Z"), vec![]),
        "routine-perf-create",
    );
    harness.tick("2030-01-01T09:00:00Z");
    let idle_started = Instant::now();
    for _ in 0..20 {
        harness.tick("2030-01-01T09:00:01Z");
    }
    let idle_ms = idle_started.elapsed().as_secs_f64() * 1000.0 / 20.0;
    let started = Instant::now();
    harness.tick("2030-01-01T10:00:05Z");
    let dispatch_ms = started.elapsed().as_secs_f64() * 1000.0;
    let ran = support::wait_until(Duration::from_secs(5), || {
        harness.open_store().runs().expect("runs").len() == 1
    });
    let started_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert!(ran, "the measured routine never started");
    println!(
        "PERF idle_tick_avg_ms={idle_ms:.2} dispatch_tick_ms={dispatch_ms:.2} run_started_ms={started_ms:.2}"
    );
}

#[test]
fn a_routine_with_overlap_skip_leaves_a_busy_agent_alone() {
    let script = include_str!("../session_pool_support/fake_sessions.py");
    let harness = Harness::new("routine-overlap", script, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha's job");
    let holder = r#"{"id":"holder","name":"Hold","agent":"alpha","enabled":true,"schedule":{"kind":"manual"},"steps":[{"kind":"agent_turn","instruction":"HOLD"}]}"#;
    create(&harness, holder, "routine-overlap-holder");
    let (status, body) = harness.post(
        "/v1/routines/holder/run",
        Some("routine-overlap-hold-run"),
        "{}",
    );
    assert_eq!(status, 202, "{body}");
    let held_id = wait_run(&harness, "running").run.run_id;
    create(
        &harness,
        &routine_body(
            "busy-check",
            at_schedule("2030-01-01T10:00:00Z"),
            vec![("overlap", Json::string("skip"))],
        ),
        "routine-overlap-create",
    );
    harness.tick("2030-01-01T10:00:05Z");
    let firing = firings(&harness, "busy-check")
        .into_iter()
        .next()
        .expect("firing");
    assert_eq!(field(&firing, "run_status"), Some("skipped"), "{firing}");
    assert_eq!(field(&firing, "skip_reason"), Some("agent_busy"));
    assert_eq!(
        harness.open_store().runs().expect("runs").len(),
        1,
        "the routine started beside the busy run"
    );
    let (status, _) = harness.post(&format!("/v1/runs/{held_id}/cancel"), None, "");
    assert_eq!(status, 202);
}

#[test]
fn a_cancelled_routine_run_is_failed_and_never_retried() {
    let harness = Harness::new("routine-cancel", support::CANCEL_ACP, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha's job");
    create(
        &harness,
        &routine_body(
            "story",
            at_schedule("2030-01-01T10:00:00Z"),
            vec![("retry", retry_policy())],
        ),
        "routine-cancel-create",
    );
    harness.tick("2030-01-01T10:00:05Z");
    let run_id = wait_run(&harness, "running").run.run_id;
    let (status, body) = harness.post(&format!("/v1/runs/{run_id}/cancel"), None, "");
    assert_eq!(status, 202, "{body}");
    let terminal = support::wait_until(Duration::from_secs(10), || {
        harness
            .open_store()
            .run(&run_id)
            .ok()
            .flatten()
            .is_some_and(|detail| detail.run.terminal)
    });
    assert!(terminal, "the cancelled run never ended");
    let firing = settle(&harness, "story", "2030-01-01T10:00:20Z", "failed");
    let attempt = firing
        .get("attempts")
        .and_then(Json::as_array)
        .and_then(|items| items.last())
        .expect("attempt");
    assert_eq!(
        attempt.get("run_state").and_then(Json::as_str),
        Some("cancelled"),
        "{firing}"
    );
    assert_eq!(
        attempt.get("side_effects_possible").and_then(Json::as_bool),
        Some(false)
    );
    let retried = harness
        .open_store()
        .records()
        .expect("records")
        .iter()
        .any(|record| field(record, "reason") == Some("routine retry scheduled"));
    assert!(!retried, "a cancelled run was scheduled for retry");
    harness.tick("2030-01-01T10:30:00Z");
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
}
