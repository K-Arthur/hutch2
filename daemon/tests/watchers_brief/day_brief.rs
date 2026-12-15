use std::time::{SystemTime, UNIX_EPOCH};

use hutch_daemon::json::Json;
use hutch_daemon::time::add_seconds;

use crate::harness::{Harness, cron_schedule, response_json};
use crate::helpers::{
    count_type, cron_at, event_status, format_epoch, get_json, lines, records_with, store_records,
    text, wait_run_terminal, watch_source, write_schedule, write_watchers,
};
use crate::support::STREAM_ACP;
use crate::verify::{verify_audit_line, verify_line};

#[test]
fn day_of_scripted_changes_builds_a_brief_with_a_source_for_every_line() {
    let mut harness = Harness::new("watchers-day-brief", STREAM_ACP, 3_600);
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let brief_epoch = ((now_secs / 60) + 2) * 60;
    let arm_epoch = brief_epoch - 7_200;
    let change1_epoch = brief_epoch - 3_600;
    let change2_epoch = brief_epoch - 1_800;
    let run_epoch = brief_epoch - 600;
    let sources = setup_sources(&harness);
    harness.write_bot(
        "alpha",
        cron_schedule(
            &cron_at(run_epoch, "America/Vancouver"),
            "America/Vancouver",
        ),
        vec![],
        "summarise the night",
    );
    write_schedule(&harness, "digest", brief_epoch);
    write_schedule(&harness, "brief", brief_epoch);
    write_watchers(&harness, sources, 60, 2);
    let armed = harness.tick(&format_epoch(arm_epoch));
    assert_eq!(event_status(&armed, "brief"), Some("armed"));
    assert_eq!(event_status(&armed, "digest"), Some("armed"));
    assert_eq!(event_status(&armed, "schedule"), Some("armed"));
    assert_eq!(
        records_with(&harness, "hutch:watcher", "watch armed").len(),
        3
    );
    harness.restart();
    script_changes(&harness, change1_epoch, change2_epoch);
    let rule_id = create_and_revoke_rule(&harness);
    let run = harness.tick(&format_epoch(run_epoch));
    assert_eq!(event_status(&run, "schedule"), Some("fired"));
    wait_run_terminal(&harness, 2);
    let brief_tick = harness.tick(&format_epoch(brief_epoch));
    assert_eq!(event_status(&brief_tick, "digest"), Some("produced"));
    assert_eq!(event_status(&brief_tick, "brief"), Some("produced"));
    let (status, brief) = get_json(&harness, "/v1/brief");
    assert_eq!(status, 200, "{brief}");
    assert_brief_header(&brief, brief_epoch);
    assert_brief_lines(&harness, &brief, &rule_id);
    assert_store_proof(&harness, &brief, &rule_id);
}

fn setup_sources(harness: &Harness) -> Vec<Json> {
    let root = harness.app_data();
    let inbox = root.join("inbox");
    let docs = root.join("watched");
    std::fs::create_dir_all(&inbox).expect("inbox dir");
    std::fs::create_dir_all(&docs).expect("docs dir");
    write_message(&inbox.join("msg-1.eml"), "1@example.com", "first");
    std::fs::write(docs.join("plan.txt"), "plan v1\n").expect("plan");
    let calendar = root.join("calendar.ics");
    write_calendar(
        &calendar,
        "standup@example.com",
        "20261215T060000Z",
        "Standup",
    );
    vec![
        watch_source("inbox", "mail", &inbox, "alpha", None),
        watch_source("calendar", "calendar", &calendar, "alpha", None),
        watch_source("watched-docs", "folder", &docs, "alpha", None),
    ]
}

fn script_changes(harness: &Harness, change1_epoch: i64, change2_epoch: i64) {
    let root = harness.app_data();
    write_message(
        &root.join("inbox").join("msg-2.eml"),
        "2@example.com",
        "second",
    );
    write_calendar(
        &root.join("calendar.ics"),
        "standup@example.com",
        "20261215T060500Z",
        "Standup moved",
    );
    std::fs::write(root.join("watched").join("notes.txt"), "notes v1\n").expect("notes");
    let first = harness.tick(&format_epoch(change1_epoch));
    assert!(
        first
            .get("events")
            .and_then(Json::as_array)
            .expect("events")
            .iter()
            .any(|event| event.get("status").and_then(Json::as_str) == Some("diff"))
    );
    std::fs::write(root.join("watched").join("plan.txt"), "plan v2\n").expect("plan update");
    std::fs::write(root.join("watched").join("extra.txt"), "extra v1\n").expect("extra");
    let second = harness.tick(&format_epoch(change2_epoch));
    let events = second
        .get("events")
        .and_then(Json::as_array)
        .expect("events");
    assert!(
        events.len() >= 2,
        "folder diff should emit watcher and trigger events"
    );
    let trigger = events
        .iter()
        .find(|event| event.get("kind").and_then(Json::as_str) == Some("trigger"))
        .expect("above-bar diff woke the trigger path");
    assert_eq!(trigger.get("status").and_then(Json::as_str), Some("fired"));
    wait_run_terminal(harness, 1);
}

fn create_and_revoke_rule(harness: &Harness) -> String {
    let now = hutch_daemon::time::now_rfc3339();
    let expires = add_seconds(&now, 86_400).expect("expiry");
    let body = Json::object(vec![
        ("action_class", Json::string("write")),
        ("scope_kind", Json::string("action_class")),
        ("scope_value", Json::string("write")),
        ("expires_at", Json::string(expires)),
        ("max_uses", Json::from(10u32)),
    ]);
    let (status, created) = harness.post(
        "/v1/standing-rules",
        Some("idem-create-rule-1"),
        &body.to_string(),
    );
    assert_eq!(status, 201, "{created}");
    let id = response_json(&created)
        .get("id")
        .and_then(Json::as_str)
        .expect("rule id")
        .to_string();
    let (status, revoked) = harness.post(
        &format!("/v1/standing-rules/{id}/revoke"),
        Some("idem-revoke-rule-1"),
        "{}",
    );
    assert_eq!(status, 200, "{revoked}");
    assert_eq!(
        response_json(&revoked).get("state").and_then(Json::as_str),
        Some("revoked")
    );
    id
}

fn assert_brief_header(brief: &Json, brief_epoch: i64) {
    let scheduled_for = format_epoch(brief_epoch);
    assert_eq!(
        brief.get("brief_id").and_then(Json::as_str),
        Some(format!("brief:{scheduled_for}").as_str())
    );
    assert_eq!(
        brief.get("prepared_at").and_then(Json::as_str),
        Some(scheduled_for.as_str())
    );
    assert_eq!(
        brief.get("window_end").and_then(Json::as_str),
        Some(scheduled_for.as_str())
    );
    assert_eq!(brief.get("no_changes").and_then(Json::as_bool), Some(false));
    assert_eq!(lines(brief, "priorities").len(), 2);
    assert_eq!(lines(brief, "overnight_changes").len(), 7);
    assert!(lines(brief, "waiting_approvals").is_empty());
    let summary = text(brief, "summary").expect("summary");
    assert!(summary.contains("2 priorities"));
    assert!(summary.contains("7 overnight changes"));
}

fn assert_brief_lines(harness: &Harness, brief: &Json, rule_id: &str) {
    let records = store_records(harness);
    for line in lines(brief, "priorities")
        .iter()
        .chain(lines(brief, "overnight_changes"))
        .chain(lines(brief, "waiting_approvals"))
    {
        verify_line(harness, line, &records);
    }
    let audit = brief
        .get("standing_rules")
        .expect("standing rules audit line");
    verify_audit_line(audit, &records);
    let counts = audit.get("counts").expect("counts");
    assert_eq!(counts.get("created").and_then(Json::as_u64), Some(1));
    assert_eq!(counts.get("revoked").and_then(Json::as_u64), Some(1));
    let rule_ids = audit
        .get("source")
        .and_then(|source| source.get("rule_ids"))
        .and_then(Json::as_array)
        .expect("rule ids");
    assert!(rule_ids.iter().any(|value| value.as_str() == Some(rule_id)));
    let changes: Vec<&Json> = lines(brief, "overnight_changes")
        .iter()
        .filter(|line| line.get("kind").and_then(Json::as_str) == Some("watcher_change"))
        .collect();
    assert_eq!(changes.len(), 5);
    let runs: Vec<&Json> = lines(brief, "overnight_changes")
        .iter()
        .filter(|line| line.get("kind").and_then(Json::as_str) == Some("overnight_run"))
        .collect();
    assert_eq!(runs.len(), 2);
}

fn assert_store_proof(harness: &Harness, brief: &Json, rule_id: &str) {
    let records = store_records(harness);
    assert_records_referenced(brief, &records);
    let stored = records_with(harness, "hutch:brief", "morning brief");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].get("raw"), Some(brief));
    assert_watcher_proof(harness, &records);
    assert_run_proof(harness, &records);
    assert_eq!(count_type(&records, "budget.tick"), 0);
    assert_eq!(count_type(&records, "run.started"), 2);
    assert!(records.iter().any(|record| {
        record
            .get("payload")
            .and_then(|payload| payload.get("rule_id"))
            .and_then(Json::as_str)
            == Some(rule_id)
    }));
}

fn assert_records_referenced(brief: &Json, records: &[Json]) {
    for seq in brief
        .get("records")
        .and_then(Json::as_array)
        .expect("records")
        .iter()
        .filter_map(Json::as_u64)
    {
        assert!(
            records
                .iter()
                .any(|record| record.get("store_seq").and_then(Json::as_u64) == Some(seq)),
            "brief cites missing store_seq {seq}"
        );
    }
}

fn assert_watcher_proof(harness: &Harness, records: &[Json]) {
    assert_eq!(
        records_with(harness, "hutch:watcher", "watch armed").len(),
        3,
        "restart must not re-arm the baseline"
    );
    let diffs = records_with(harness, "hutch:watcher", "watch diff");
    assert_eq!(diffs.len(), 4);
    let below = diffs
        .iter()
        .filter(|record| {
            record
                .get("raw")
                .and_then(|raw| raw.get("wake_required"))
                .and_then(Json::as_bool)
                == Some(false)
        })
        .count();
    assert_eq!(below, 3);
    let mail_diff = diffs
        .iter()
        .find(|record| {
            record
                .get("raw")
                .and_then(|raw| raw.get("source_id"))
                .and_then(Json::as_str)
                == Some("inbox")
        })
        .and_then(|record| record.get("raw"))
        .expect("mail diff");
    assert_eq!(
        mail_diff.get("wake_required").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        mail_diff
            .get("bar")
            .and_then(|bar| bar.get("min_changed_items"))
            .and_then(Json::as_u64),
        Some(2)
    );
    assert_eq!(count_type(records, "budget.tick"), 0);
}

fn assert_run_proof(harness: &Harness, records: &[Json]) {
    let origins: Vec<&str> = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("run.started"))
        .filter_map(|record| {
            record
                .get("source")
                .and_then(|source| source.get("ref"))
                .and_then(Json::as_str)
        })
        .collect();
    assert!(origins.contains(&"schedule:alpha"));
    assert!(origins.contains(&"trigger:watch:alpha:watched-docs"));
    assert!(origins.iter().all(|origin| *origin != "watcher"));
    let fired = records_with(harness, "hutch:scheduler", "trigger fired");
    assert_eq!(fired.len(), 1);
    assert_eq!(
        fired[0]
            .get("raw")
            .and_then(|raw| raw.get("trigger_kind"))
            .and_then(Json::as_str),
        Some("watch")
    );
    let fired_run = fired[0]
        .get("raw")
        .and_then(|raw| raw.get("run_id"))
        .and_then(Json::as_str)
        .expect("trigger run id");
    let detail = harness
        .open_store()
        .run(fired_run)
        .expect("run detail")
        .expect("run detail");
    assert_eq!(
        detail
            .events
            .iter()
            .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
            .and_then(|event| event.get("source"))
            .and_then(|source| source.get("ref"))
            .and_then(Json::as_str),
        Some("trigger:watch:alpha:watched-docs")
    );
}

fn write_message(path: &std::path::Path, message_id: &str, subject: &str) {
    let body = format!("Message-ID: <{message_id}>\nSubject: {subject}\n\nbody\n");
    std::fs::write(path, body).expect("write message");
}

fn write_calendar(path: &std::path::Path, uid: &str, stamp: &str, summary: &str) {
    let body = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:{stamp}\r\nDTSTART:20261216T160000Z\r\nSUMMARY:{summary}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    std::fs::write(path, body).expect("write calendar");
}
