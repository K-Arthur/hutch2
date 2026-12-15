use std::time::Duration;

use hutch_daemon::json::Json;
use hutch_daemon::scheduler::{Timezone, format_utc};
use hutch_daemon::store::RunDetail;

use crate::harness::{Harness, response_json};
use crate::support;

pub fn event_status<'a>(tick: &'a Json, kind: &str) -> Option<&'a str> {
    tick.get("events")
        .and_then(Json::as_array)?
        .iter()
        .find(|event| event.get("kind").and_then(Json::as_str) == Some(kind))?
        .get("status")
        .and_then(Json::as_str)
}

pub fn wait_run(harness: &Harness, wanted: &str) -> RunDetail {
    let found = support::wait_until(Duration::from_secs(5), || {
        let runs = harness.open_store().runs().expect("runs");
        runs.iter().any(|run| run.state == wanted)
    });
    assert!(found, "no run reached {wanted}");
    let store = harness.open_store();
    let run = store.runs().expect("runs").into_iter().next().expect("run");
    store.run(&run.run_id).expect("detail").expect("detail")
}

pub fn write_digest_schedule(harness: &Harness, epoch: i64) {
    let expression = cron_at(epoch, "America/Vancouver");
    let directory = harness.app_data().join("scheduler");
    std::fs::create_dir_all(&directory).expect("scheduler dir");
    let value = Json::object(vec![
        ("expression", Json::string(expression)),
        ("timezone", Json::string("America/Vancouver")),
    ]);
    std::fs::write(directory.join("digest.json"), value.to_string()).expect("digest config");
}

pub fn cron_at(epoch: i64, timezone: &str) -> String {
    let zone = Timezone::load(timezone).expect("zone");
    let local = zone.local(epoch);
    format!(
        "{} {} {} {} *",
        local.minute, local.hour, local.day, local.month
    )
}

pub fn format_epoch(epoch: i64) -> String {
    format_utc(epoch)
}

pub fn scheduler_record(harness: &Harness, reason: &str) -> Json {
    harness
        .open_store()
        .records()
        .expect("records")
        .into_iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:scheduler")
                && record.get("reason").and_then(Json::as_str) == Some(reason)
        })
        .expect("scheduler record")
}

pub fn raw_text<'a>(record: &'a Json, key: &str) -> Option<&'a str> {
    record.get("raw")?.get(key)?.as_str()
}

pub fn raw_u64(record: &Json, key: &str) -> Option<u64> {
    record.get("raw")?.get(key)?.as_u64()
}

pub fn pending_approval(harness: &Harness, run_id: &str) -> Json {
    let found = support::wait_until(Duration::from_secs(5), || {
        let (status, body) = harness.get("/v1/approvals?state=pending");
        if status != 200 {
            return false;
        }
        response_json(&body).as_array().is_some_and(|items| {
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
