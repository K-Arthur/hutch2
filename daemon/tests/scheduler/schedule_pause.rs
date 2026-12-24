use hutch_daemon::json::Json;

use crate::harness::{Harness, cron_schedule, manual_schedule, response_json};
use crate::helpers::{event_status, raw_text, scheduler_record};
use crate::support::STREAM_ACP;

fn run_count(harness: &Harness) -> usize {
    harness.open_store().runs().expect("runs").len()
}

#[test]
fn a_paused_assistant_skips_its_schedule_and_does_not_catch_up_on_resume() {
    let harness = Harness::new("scheduler-paused", STREAM_ACP, 60);
    harness.write_bot(
        "alpha",
        cron_schedule("15 10 * * *", "America/Vancouver"),
        vec![],
        "check overnight inbox",
    );
    let armed = harness.tick("2026-12-15T16:00:00Z");
    assert_eq!(event_status(&armed, "schedule"), Some("armed"));
    harness.set_paused("alpha", true);
    let skipped = harness.tick("2026-12-15T17:15:00Z");
    assert_eq!(event_status(&skipped, "schedule"), Some("skipped"));
    let record = scheduler_record(&harness, "schedule skipped");
    assert_eq!(raw_text(&record, "reason"), Some("paused"));
    assert_eq!(run_count(&harness), 0, "a paused assistant must not run");
    harness.set_paused("alpha", false);
    let quiet = harness.tick("2026-12-15T18:00:00Z");
    assert!(
        event_status(&quiet, "schedule").is_none(),
        "resuming must not replay the occurrence that was skipped"
    );
    assert_eq!(run_count(&harness), 0);
    let next_day = harness.tick("2026-12-16T17:15:00Z");
    assert_eq!(event_status(&next_day, "schedule"), Some("fired"));
}

#[test]
fn a_paused_assistant_ignores_file_changes_and_resumes_from_the_new_baseline() {
    let harness = Harness::new("scheduler-paused-file", STREAM_ACP, 60);
    let watched = harness.app_data().join("watched.txt");
    std::fs::write(&watched, "version-one").expect("watch file");
    let trigger = Json::object(vec![
        ("kind", Json::string("file")),
        ("path", Json::string(watched.to_string_lossy().as_ref())),
    ]);
    harness.write_bot("alpha", manual_schedule(), vec![trigger], "summarise file");
    let armed = harness.tick("2026-12-15T18:00:00Z");
    assert_eq!(event_status(&armed, "trigger"), Some("armed"));
    harness.set_paused("alpha", true);
    std::fs::write(&watched, "version-two-changed").expect("change file");
    let skipped = harness.tick("2026-12-15T18:00:01Z");
    assert_eq!(event_status(&skipped, "trigger"), Some("skipped"));
    let record = scheduler_record(&harness, "trigger skipped");
    assert_eq!(raw_text(&record, "reason"), Some("paused"));
    assert_eq!(run_count(&harness), 0);
    harness.set_paused("alpha", false);
    let quiet = harness.tick("2026-12-15T18:00:02Z");
    assert!(
        event_status(&quiet, "trigger").is_none(),
        "the change made while paused must not fire after resume"
    );
    std::fs::write(&watched, "version-three-after-resume").expect("change again");
    let fired = harness.tick("2026-12-15T18:00:03Z");
    assert_eq!(event_status(&fired, "trigger"), Some("fired"));
}

#[test]
fn a_paused_assistant_reports_a_skipped_webhook() {
    let harness = Harness::new("scheduler-paused-webhook", STREAM_ACP, 60);
    let trigger = Json::object(vec![
        ("kind", Json::string("webhook")),
        ("path", Json::string("/deploy")),
    ]);
    harness.write_bot("alpha", manual_schedule(), vec![trigger], "handle deploy");
    harness.set_paused("alpha", true);
    let (status, body) = harness.post("/v1/triggers/webhook/deploy", None, r#"{"revision":"a1"}"#);
    assert_eq!(status, 200, "{body}");
    let report = response_json(&body);
    let results = report
        .get("results")
        .and_then(Json::as_array)
        .expect("results");
    assert_eq!(
        results[0].get("status").and_then(Json::as_str),
        Some("skipped")
    );
    assert_eq!(
        results[0].get("detail").and_then(Json::as_str),
        Some("paused")
    );
    assert_eq!(run_count(&harness), 0);
}

#[test]
fn an_unreadable_pause_file_skips_the_firing_instead_of_running() {
    let harness = Harness::new("scheduler-pause-unreadable", STREAM_ACP, 60);
    harness.write_bot(
        "alpha",
        cron_schedule("15 10 * * *", "America/Vancouver"),
        vec![],
        "check overnight inbox",
    );
    harness.tick("2026-12-15T16:00:00Z");
    let dir = harness.app_data().join("bot-state");
    std::fs::create_dir_all(&dir).expect("state dir");
    std::fs::write(dir.join("alpha.json"), "this is not json").expect("corrupt file");
    let skipped = harness.tick("2026-12-15T17:15:00Z");
    assert_eq!(event_status(&skipped, "schedule"), Some("skipped"));
    let record = scheduler_record(&harness, "schedule skipped");
    assert_eq!(raw_text(&record, "reason"), Some("pause_state_unreadable"));
    assert_eq!(run_count(&harness), 0);
}
