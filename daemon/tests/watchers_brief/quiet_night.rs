use std::time::{SystemTime, UNIX_EPOCH};

use hutch_daemon::json::Json;

use crate::harness::{Harness, response_json};
use crate::helpers::{
    count_type, event_status, format_epoch, get_json, lines, records_with, store_records, text,
    watch_source, write_schedule, write_watchers,
};
use crate::support::STREAM_ACP;
use crate::verify::verify_audit_line;

#[test]
fn no_change_night_says_so_plainly_with_the_audit_line_and_zero_model_calls() {
    let mut harness = Harness::new("watchers-quiet-night", STREAM_ACP, 3_600);
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let brief_epoch = ((now_secs / 60) + 2) * 60;
    let arm_epoch = brief_epoch - 3_600;
    let poll_epoch = brief_epoch - 1_800;
    let sources = setup_sources(&harness);
    write_schedule(&harness, "digest", brief_epoch);
    write_schedule(&harness, "brief", brief_epoch);
    write_watchers(&harness, sources, 60, 2);
    harness.tick(&format_epoch(arm_epoch));
    let (status, body) = harness.get("/v1/brief");
    assert_eq!(status, 404, "{body}");
    let problem = response_json(&body);
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("brief_not_ready")
    );
    harness.restart();
    harness.tick(&format_epoch(poll_epoch));
    let brief_tick = harness.tick(&format_epoch(brief_epoch));
    assert_eq!(event_status(&brief_tick, "digest"), Some("produced"));
    assert_eq!(event_status(&brief_tick, "brief"), Some("produced"));
    let (status, brief) = get_json(&harness, "/v1/brief");
    assert_eq!(status, 200, "{brief}");
    assert_quiet_brief(&brief, brief_epoch);
    let records = store_records(&harness);
    verify_audit_line(brief.get("standing_rules").expect("audit"), &records);
    assert_quiet_store(&harness, &records, &brief);
}

fn setup_sources(harness: &Harness) -> Vec<Json> {
    let root = harness.app_data();
    let inbox = root.join("inbox");
    let docs = root.join("watched");
    std::fs::create_dir_all(&inbox).expect("inbox");
    std::fs::create_dir_all(&docs).expect("docs");
    std::fs::write(inbox.join("msg-1.eml"), "Message-ID: <1@example.com>\n").expect("mail");
    std::fs::write(docs.join("plan.txt"), "plan v1\n").expect("plan");
    let calendar = root.join("calendar.ics");
    std::fs::write(
        &calendar,
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:standup@example.com\r\nDTSTAMP:20261215T060000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    )
    .expect("calendar");
    vec![
        watch_source("inbox", "mail", &inbox, "alpha", None),
        watch_source("calendar", "calendar", &calendar, "alpha", None),
        watch_source("watched-docs", "folder", &docs, "alpha", None),
    ]
}

fn assert_quiet_brief(brief: &Json, brief_epoch: i64) {
    assert_eq!(
        brief.get("prepared_at").and_then(Json::as_str),
        Some(format_epoch(brief_epoch).as_str())
    );
    assert_eq!(brief.get("no_changes").and_then(Json::as_bool), Some(true));
    assert_eq!(
        brief.get("summary").and_then(Json::as_str),
        Some("No changes overnight.")
    );
    assert!(lines(brief, "priorities").is_empty());
    assert!(lines(brief, "overnight_changes").is_empty());
    assert!(lines(brief, "waiting_approvals").is_empty());
    let audit = brief
        .get("standing_rules")
        .expect("standing rules audit line");
    let counts = audit.get("counts").expect("counts");
    for key in ["created", "used", "expired", "revoked"] {
        assert_eq!(counts.get(key).and_then(Json::as_u64), Some(0), "{key}");
    }
    assert_eq!(
        audit
            .get("source")
            .and_then(|source| source.get("records"))
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(0)
    );
    let text = audit.get("text").and_then(Json::as_str).expect("text");
    assert!(text.contains("0 created, 0 used, 0 expired, 0 revoked"));
}

fn assert_quiet_store(harness: &Harness, records: &[Json], brief: &Json) {
    assert_eq!(
        records_with(harness, "hutch:watcher", "watch armed").len(),
        3
    );
    assert!(
        records_with(harness, "hutch:watcher", "watch checked").len() >= 3,
        "the watchers polled across the night"
    );
    assert!(records_with(harness, "hutch:watcher", "watch diff").is_empty());
    assert_eq!(count_type(records, "budget.tick"), 0);
    assert_eq!(count_type(records, "run.started"), 0);
    assert!(records_with(harness, "hutch:scheduler", "trigger attempt").is_empty());
    assert!(records_with(harness, "hutch:scheduler", "trigger fired").is_empty());
    let stored = records_with(harness, "hutch:brief", "morning brief");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].get("raw"), Some(brief));
    assert!(text(brief, "summary").is_some());
}
