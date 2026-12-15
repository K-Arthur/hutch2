use std::path::Path;
use std::time::Duration;

use hutch_daemon::json::Json;
use hutch_daemon::scheduler::{Timezone, format_utc};
use hutch_daemon::sha256::sha256_hex;
use hutch_daemon::store::RunDetail;

use crate::harness::{Harness, response_json};
use crate::support;

pub fn write_watchers(harness: &Harness, sources: Vec<Json>, poll_seconds: u64, wake_bar: u64) {
    let directory = harness.app_data().join("watchers");
    std::fs::create_dir_all(&directory).expect("watchers dir");
    let value = Json::object(vec![
        ("schema_version", Json::string("1.0.0")),
        ("poll_seconds", Json::from(poll_seconds)),
        (
            "wake_bar",
            Json::object(vec![("min_changed_items", Json::from(wake_bar))]),
        ),
        ("sources", Json::Array(sources)),
    ]);
    std::fs::write(directory.join("config.json"), value.to_string()).expect("watcher config");
}

pub fn watch_source(
    id: &str,
    kind: &str,
    path: &Path,
    bot_id: &str,
    wake_bar: Option<u64>,
) -> Json {
    let mut entries = vec![
        ("id", Json::string(id)),
        ("kind", Json::string(kind)),
        ("path", Json::string(path.to_string_lossy().as_ref())),
        ("bot_id", Json::string(bot_id)),
    ];
    if let Some(bar) = wake_bar {
        entries.push((
            "wake_bar",
            Json::object(vec![("min_changed_items", Json::from(bar))]),
        ));
    }
    Json::object(entries)
}

pub fn write_schedule(harness: &Harness, name: &str, epoch: i64) {
    let expression = cron_at(epoch, "America/Vancouver");
    let directory = harness.app_data().join("scheduler");
    std::fs::create_dir_all(&directory).expect("scheduler dir");
    let value = Json::object(vec![
        ("expression", Json::string(expression)),
        ("timezone", Json::string("America/Vancouver")),
    ]);
    std::fs::write(directory.join(format!("{name}.json")), value.to_string())
        .expect("schedule config");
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

pub fn event_status<'a>(tick: &'a Json, kind: &str) -> Option<&'a str> {
    tick.get("events")
        .and_then(Json::as_array)?
        .iter()
        .find(|event| event.get("kind").and_then(Json::as_str) == Some(kind))?
        .get("status")
        .and_then(Json::as_str)
}

pub fn store_records(harness: &Harness) -> Vec<Json> {
    harness.open_store().records().expect("records")
}

pub fn records_with(harness: &Harness, source: &str, reason: &str) -> Vec<Json> {
    store_records(harness)
        .into_iter()
        .filter(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some(source)
                && record.get("reason").and_then(Json::as_str) == Some(reason)
        })
        .collect()
}

pub fn count_type(records: &[Json], kind: &str) -> usize {
    records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some(kind))
        .count()
}

pub fn wait_run_terminal(harness: &Harness, count: usize) -> Vec<RunDetail> {
    let done = support::wait_until(Duration::from_secs(10), || {
        let runs = harness.open_store().runs().expect("runs");
        runs.len() >= count && runs.iter().all(|run| run.terminal)
    });
    assert!(done, "runs did not reach {count} terminal runs");
    let store = harness.open_store();
    store
        .runs()
        .expect("runs")
        .into_iter()
        .filter_map(|run| store.run(&run.run_id).expect("detail"))
        .collect()
}

pub fn wait_run_state(harness: &Harness, wanted: &str) -> RunDetail {
    let found = support::wait_until(Duration::from_secs(10), || {
        harness
            .open_store()
            .runs()
            .expect("runs")
            .iter()
            .any(|run| run.state == wanted)
    });
    if !found {
        let store = harness.open_store();
        let records = store.records().expect("records");
        panic!(
            "no run reached {wanted}; runs={:?} records={records:?}",
            store.runs().expect("runs")
        );
    }
    let store = harness.open_store();
    let run = store
        .runs()
        .expect("runs")
        .into_iter()
        .find(|run| run.state == wanted)
        .expect("run");
    store.run(&run.run_id).expect("detail").expect("detail")
}

pub fn get_json(harness: &Harness, path: &str) -> (u16, Json) {
    let (status, body) = harness.get(path);
    let json = if body.trim().is_empty() {
        Json::Null
    } else {
        response_json(&body)
    };
    (status, json)
}

pub fn calendar_block_hash(text: &str, uid: &str) -> Option<String> {
    let lines = unfold(text);
    let mut inside = false;
    let mut block: Vec<String> = Vec::new();
    for line in lines {
        if line == "BEGIN:VEVENT" {
            inside = true;
            block.clear();
        } else if line == "END:VEVENT" {
            let has_uid = block
                .iter()
                .any(|line| line.strip_prefix("UID:").map(str::trim) == Some(uid));
            if has_uid {
                return Some(sha256_hex(block.join("\n").as_bytes()));
            }
            inside = false;
        } else if inside {
            block.push(line);
        }
    }
    None
}

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if (line.starts_with(' ') || line.starts_with('\t'))
            && let Some(last) = lines.last_mut()
        {
            last.push_str(&line[1..]);
            continue;
        }
        lines.push(line.to_string());
    }
    lines
}

pub fn text<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Json::as_str)
        .filter(|text| !text.is_empty())
}

pub fn lines<'a>(brief: &'a Json, key: &str) -> &'a [Json] {
    brief
        .get(key)
        .and_then(Json::as_array)
        .unwrap_or_else(|| panic!("brief has no {key} array"))
}
