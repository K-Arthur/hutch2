use std::time::Duration;

use hutch_daemon::json::Json;
use hutch_daemon::store::RunDetail;
use hutch_daemon::time::add_seconds;

use crate::harness::{Harness, manual_schedule, response_json};
use crate::support::{self, PERMISSION_ACP};

#[test]
fn file_change_trigger_fires_run_and_parks_same_as_schedule() {
    let harness = Harness::new("scheduler-file", PERMISSION_ACP, 3_600);
    let watched = harness.app_data().join("watched.txt");
    std::fs::write(&watched, "version-one").expect("watch file");
    let trigger = Json::object(vec![
        ("kind", Json::string("file")),
        ("path", Json::string(watched.to_string_lossy().as_ref())),
    ]);
    harness.write_bot(
        "alpha",
        manual_schedule(),
        vec![trigger],
        "summarise watched file",
    );
    let armed = harness.tick("2026-12-15T18:00:00Z");
    assert_eq!(event_status(&armed, "trigger"), Some("armed"));
    std::fs::write(&watched, "version-two-changed").expect("change file");
    let fired = harness.tick("2026-12-15T18:00:01Z");
    assert_eq!(event_status(&fired, "trigger"), Some("fired"));
    let detail = wait_run(&harness, "waiting_approval");
    assert_trigger_run(&harness, &detail);
    let approval = pending_approval(&harness, &detail.run.run_id);
    assert_park_ttl(&approval);
    std::fs::write(&watched, "version-three-more-changed").expect("change file again");
    let skipped = harness.tick("2026-12-15T18:00:02Z");
    assert_eq!(event_status(&skipped, "trigger"), Some("skipped"));
    assert_trigger_busy(&harness, &detail.run.run_id);
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
    let quiet = harness.tick("2026-12-15T18:00:03Z");
    assert_eq!(event_status(&quiet, "trigger"), None);
}

#[test]
fn webhook_trigger_fires_through_route_and_parks_same_way() {
    let harness = Harness::new("scheduler-webhook", PERMISSION_ACP, 3_600);
    let trigger = Json::object(vec![
        ("kind", Json::string("webhook")),
        ("path", Json::string("/deploy")),
    ]);
    harness.write_bot(
        "alpha",
        manual_schedule(),
        vec![trigger],
        "handle deploy webhook",
    );
    let (status, body) = harness.post(
        "/v1/triggers/webhook/deploy",
        None,
        r#"{"revision":"abc123"}"#,
    );
    assert_eq!(status, 200, "{body}");
    let report = response_json(&body);
    assert_eq!(report.get("matched").and_then(Json::as_u64), Some(1));
    let results = report
        .get("results")
        .and_then(Json::as_array)
        .expect("results");
    assert_eq!(
        results[0].get("status").and_then(Json::as_str),
        Some("fired")
    );
    let detail = wait_run(&harness, "waiting_approval");
    assert_eq!(
        detail
            .events
            .iter()
            .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
            .and_then(|event| event.get("source"))
            .and_then(|source| source.get("ref"))
            .and_then(Json::as_str),
        Some("trigger:alpha:0")
    );
    let fired = trigger_record(&harness, "trigger fired");
    assert_eq!(
        fired
            .get("raw")
            .and_then(|raw| raw.get("run_id"))
            .and_then(Json::as_str),
        Some(detail.run.run_id.as_str())
    );
    let attempt = trigger_record(&harness, "trigger attempt");
    assert_eq!(
        attempt
            .get("raw")
            .and_then(|raw| raw.get("event"))
            .and_then(|event| event.get("path"))
            .and_then(Json::as_str),
        Some("/deploy")
    );
    let approval = pending_approval(&harness, &detail.run.run_id);
    assert_park_ttl(&approval);
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
}

#[test]
fn scripted_email_arrival_trigger_fires_and_parks() {
    let harness = Harness::new("scheduler-email", PERMISSION_ACP, 3_600);
    let trigger = Json::object(vec![
        ("kind", Json::string("email")),
        ("subject_contains", Json::string("invoice")),
    ]);
    harness.write_bot(
        "alpha",
        manual_schedule(),
        vec![trigger],
        "process incoming invoice",
    );
    let result = harness.email(
        "billing@example.com",
        "invoice 42",
        "msg-1@example.com",
        "2026-12-15T18:00:00Z",
    );
    assert_eq!(result.get("matched").and_then(Json::as_u64), Some(1));
    let results = result
        .get("results")
        .and_then(Json::as_array)
        .expect("results");
    assert_eq!(
        results[0].get("status").and_then(Json::as_str),
        Some("fired")
    );
    let detail = wait_run(&harness, "waiting_approval");
    assert_eq!(
        detail
            .events
            .iter()
            .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
            .and_then(|event| event.get("source"))
            .and_then(|source| source.get("ref"))
            .and_then(Json::as_str),
        Some("trigger:alpha:0")
    );
    assert!(detail.run.prompt.contains("process incoming invoice"));
    assert!(detail.run.prompt.contains("\"kind\":\"email\""));
    let fired = trigger_record(&harness, "trigger fired");
    assert_eq!(
        fired
            .get("raw")
            .and_then(|raw| raw.get("run_id"))
            .and_then(Json::as_str),
        Some(detail.run.run_id.as_str())
    );
    let approval = pending_approval(&harness, &detail.run.run_id);
    assert_park_ttl(&approval);
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
}

fn event_status<'a>(tick: &'a Json, kind: &str) -> Option<&'a str> {
    tick.get("events")
        .and_then(Json::as_array)?
        .iter()
        .find(|event| event.get("kind").and_then(Json::as_str) == Some(kind))?
        .get("status")
        .and_then(Json::as_str)
}

fn wait_run(harness: &Harness, wanted: &str) -> RunDetail {
    let found = support::wait_until(Duration::from_secs(5), || {
        harness
            .open_store()
            .runs()
            .expect("runs")
            .iter()
            .any(|run| run.state == wanted)
    });
    assert!(found, "no run reached {wanted}");
    let store = harness.open_store();
    let run = store.runs().expect("runs").into_iter().next().expect("run");
    store.run(&run.run_id).expect("detail").expect("detail")
}

fn assert_trigger_run(harness: &Harness, detail: &RunDetail) {
    assert_eq!(detail.run.bot_id, "alpha");
    assert!(detail.run.prompt.contains("summarise watched file"));
    assert!(detail.run.prompt.contains("\"kind\":\"file\""));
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
        Some("trigger:alpha:0")
    );
    let run_record = detail
        .unmapped
        .iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:scheduler")
                && record.get("reason").and_then(Json::as_str) == Some("trigger run")
        })
        .expect("trigger run record");
    assert_eq!(
        run_record
            .get("raw")
            .and_then(|raw| raw.get("trigger_kind"))
            .and_then(Json::as_str),
        Some("file")
    );
    let fired = trigger_record(harness, "trigger fired");
    assert_eq!(
        fired
            .get("raw")
            .and_then(|raw| raw.get("run_id"))
            .and_then(Json::as_str),
        Some(detail.run.run_id.as_str())
    );
    let attempt = trigger_record(harness, "trigger attempt");
    assert_eq!(
        attempt
            .get("raw")
            .and_then(|raw| raw.get("event"))
            .and_then(|event| event.get("kind"))
            .and_then(Json::as_str),
        Some("file")
    );
}

fn trigger_record(harness: &Harness, reason: &str) -> Json {
    harness
        .open_store()
        .records()
        .expect("records")
        .into_iter()
        .rfind(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:scheduler")
                && record.get("reason").and_then(Json::as_str) == Some(reason)
        })
        .expect("trigger record")
}

fn pending_approval(harness: &Harness, run_id: &str) -> Json {
    let found = support::wait_until(Duration::from_secs(5), || {
        let (status, body) = harness.get("/v1/approvals?state=pending");
        status == 200
            && response_json(&body).as_array().is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.get("run_id").and_then(Json::as_str) == Some(run_id))
            })
    });
    assert!(found, "no pending approval");
    let (_, body) = harness.get("/v1/approvals?state=pending");
    response_json(&body)
        .as_array()
        .expect("approvals")
        .iter()
        .find(|item| item.get("run_id").and_then(Json::as_str) == Some(run_id))
        .cloned()
        .expect("approval")
}

fn assert_park_ttl(approval: &Json) {
    let requested = approval
        .get("requested_at")
        .and_then(Json::as_str)
        .expect("requested_at");
    let expires = approval
        .get("expires_at")
        .and_then(Json::as_str)
        .expect("expires_at");
    assert_eq!(add_seconds(requested, 3_600).as_deref(), Some(expires));
}

fn assert_trigger_busy(harness: &Harness, run_id: &str) {
    let skipped = trigger_record(harness, "trigger skipped");
    let raw = skipped.get("raw").expect("raw");
    assert_eq!(raw.get("reason").and_then(Json::as_str), Some("bot_busy"));
    assert_eq!(
        raw.get("existing_run_id").and_then(Json::as_str),
        Some(run_id)
    );
    assert_eq!(
        raw.get("existing_run_state").and_then(Json::as_str),
        Some("waiting_approval")
    );
}
