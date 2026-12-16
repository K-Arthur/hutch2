use crate::model::BotView;
use crate::work::routines::*;
use crate::work::schedule::parse_utc;
use serde_json::json;
fn bot_with_schedule() -> BotView {
    let schedule: crate::model::BotSchedule = serde_json::from_value(json!({
        "kind": "cron",
        "expression": "0 7 * * *",
        "timezone": "America/Vancouver"
    }))
    .expect("schedule");
    BotView {
        id: "alpha".into(),
        configured: true,
        name: "Mail".into(),
        job_description: "Morning brief".into(),
        schedule: Some(schedule),
        triggers: Some(vec![]),
        ..BotView::default()
    }
}

#[test]
fn next_run_uses_the_bot_schedule_and_last_outcome_includes_skips() {
    let bot = bot_with_schedule();
    let records = vec![
        json!({
            "store_seq": 1, "record_kind": "unmapped", "source": "hutch:scheduler",
            "reason": "schedule armed",
            "raw": {"bot_id": "alpha", "fingerprint": "0 7 * * *|America/Vancouver", "expression": "0 7 * * *", "timezone": "America/Vancouver", "armed_at": "2026-12-14T14:00:00Z"}
        }),
        json!({
            "store_seq": 2, "record_kind": "unmapped", "source": "hutch:scheduler",
            "reason": "schedule fired",
            "raw": {"bot_id": "alpha", "fingerprint": "0 7 * * *|America/Vancouver", "expression": "0 7 * * *", "timezone": "America/Vancouver", "scheduled_for": "2026-12-15T14:00:00Z", "scheduled_for_local": "2026-12-15T07:00:00", "run_id": "run-1", "skipped_occurrences": 1}
        }),
        json!({
            "store_seq": 3, "record_kind": "unmapped", "source": "hutch:scheduler",
            "reason": "schedule skipped",
            "raw": {"bot_id": "alpha", "fingerprint": "0 7 * * *|America/Vancouver", "expression": "0 7 * * *", "timezone": "America/Vancouver", "scheduled_for": "2026-12-16T14:00:00Z", "scheduled_for_local": "2026-12-16T07:00:00", "reason": "bot_busy", "existing_run_id": "run-0", "existing_run_state": "waiting_approval", "skipped_occurrences": 0}
        }),
    ];
    let now = parse_utc("2026-12-16T15:00:00Z").expect("now");
    let routines = build_routines(&[bot], &records, &WatchersView::default(), now);
    assert_eq!(routines.len(), 1);
    assert_eq!(
        routines[0].next_label,
        "2026-12-17T14:00:00Z · 2026-12-17T07:00:00 America/Vancouver"
    );
    let outcome = routines[0].outcome.as_ref().expect("outcome");
    assert_eq!(outcome.status, "skipped");
    assert!(outcome.detail.contains("bot_busy"));
    assert!(outcome.detail.contains("run-0"));
    assert_eq!(outcome.run_id.as_deref(), Some("run-0"));
}

#[test]
fn triggers_and_watchers_show_outcome_records() {
    let mut bot = bot_with_schedule();
    bot.schedule = None;
    bot.triggers = Some(vec![
        serde_json::from_value(json!({"kind":"webhook","path":"/hooks/job"})).expect("trigger"),
    ]);
    let watchers = WatchersView {
        present: true,
        poll_seconds: 60,
        wake_bar: 1,
        sources: vec![WatchSourceView {
            id: "docs".into(),
            kind: "folder".into(),
            path: "watched".into(),
            bot_id: "alpha".into(),
            poll_seconds: 30,
            wake_bar: 2,
        }],
        error: None,
    };
    let records = vec![json!({
        "store_seq": 4, "record_kind": "unmapped", "source": "hutch:scheduler",
        "reason": "trigger fired",
        "raw": {"bot_id": "alpha", "trigger_key": "alpha:0", "trigger_kind": "webhook", "run_id": "run-trig", "fired_at": "2026-12-16T12:00:00Z"}
    })];
    let routines = build_routines(&[bot], &records, &watchers, 0);
    assert_eq!(routines.len(), 2);
    assert_eq!(routines[0].cadence, "event trigger · webhook /hooks/job");
    assert_eq!(
        routines[0].outcome.as_ref().map(|o| o.detail.as_str()),
        Some("fired → run run-trig")
    );
    assert_eq!(routines[1].kind, RoutineKind::Watch);
    assert_eq!(routines[1].cadence, "watcher · folder watched");
}
