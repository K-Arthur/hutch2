use std::path::Path;
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;

use crate::checks::{
    assert_lossless, binding, cancel_run, event_of, events, parse_log, run_id, unmapped,
    wait_process_gone,
};
use crate::support::Harness;

const FAKE_CANCEL: &str = include_str!("fake_cancel.py");

#[test]
fn cancel_ack_is_not_completion_and_stop_ends_cancelled() {
    let harness = Harness::new("coding-cancel", FAKE_CANCEL);
    let run = harness.start_coding("Write a long answer.", "idem-cancel-run-1");
    let id = run_id(&run);
    harness.wait_state(&id, "running");
    let (status, cancelled) = cancel_run(harness.port, &id);
    assert_eq!(status, 202, "{cancelled}");
    assert_eq!(
        cancelled.get("state").and_then(Json::as_str),
        Some("cancelling")
    );
    assert_eq!(
        cancelled.get("terminal").and_then(Json::as_bool),
        Some(false)
    );
    let log_path = harness.root().join("fake.log");
    wait_cancel_ack_and_system_event(&harness, &id, &log_path);
    std::fs::write(harness.root().join("trigger.txt"), b"go").expect("trigger");
    let terminal = harness.wait_terminal(&id);
    assert_cancelled_terminal(&terminal, &id);
    assert_lossless(&harness, &terminal, &id);
    assert_cleanup(&harness, &id, &log_path);
}

fn wait_cancel_ack_and_system_event(harness: &Harness, id: &str, log_path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let log = parse_log(log_path);
        let detail = harness.detail(id);
        if log.contains("cancel-ack") && has_turn_cancelled(&detail) {
            assert_eq!(
                detail
                    .get("run")
                    .and_then(|run| run.get("terminal"))
                    .and_then(Json::as_bool),
                Some(false),
                "cancel acknowledgement was treated as completion"
            );
            let calls = detail
                .get("tool_calls")
                .and_then(Json::as_array)
                .map(<[Json]>::len)
                .unwrap_or(0);
            assert_eq!(calls, 0, "turn-cancelled became a tool card");
            return;
        }
        if Instant::now() >= deadline {
            panic!("cancel acknowledgement never appeared: {detail}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn has_turn_cancelled(detail: &Json) -> bool {
    unmapped(detail).iter().any(|record| {
        record
            .get("raw")
            .and_then(|raw| raw.get("params"))
            .and_then(|params| params.get("update"))
            .and_then(|update| update.get("name"))
            .and_then(Json::as_str)
            == Some("turn-cancelled")
    })
}

fn assert_cancelled_terminal(terminal: &Json, _id: &str) {
    assert_eq!(crate::support::run_state(terminal), "cancelled");
    let events = events(terminal);
    let ended = event_of(&events, "run.ended").expect("run.ended");
    assert_eq!(
        ended
            .get("payload")
            .and_then(|payload| payload.get("stop_reason"))
            .and_then(Json::as_str),
        Some("cancelled")
    );
    assert_eq!(
        ended
            .get("payload")
            .and_then(|payload| payload.get("content"))
            .and_then(Json::as_str),
        Some("half ")
    );
    assert!(unmapped(terminal).iter().any(|record| {
        record
            .get("reason")
            .and_then(Json::as_str)
            .is_some_and(|reason| reason.contains("turn-cancelled"))
    }));
}

fn assert_cleanup(harness: &Harness, id: &str, log_path: &Path) {
    let records = harness.store().records().expect("records");
    let binding_record = binding(&records, id).expect("binding");
    let pid = binding_record
        .get("raw")
        .and_then(|raw| raw.get("pid"))
        .and_then(Json::as_u32)
        .expect("pid");
    wait_process_gone(pid);
    assert!(parse_log(log_path).contains("session/close"));
}
