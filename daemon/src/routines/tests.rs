use crate::json::{Json, parse};
use crate::scheduler::parse_utc;

use super::model::{self, MissedPolicy, Overlap, RoutineSchedule};
use super::timing::{self, Verdict};

const NOW: &str = "2030-01-01T00:00:00Z";

fn body(schedule: &str, extra: &str) -> Json {
    parse(&format!(
        r#"{{"id":"r1","name":"R","agent":"alpha","schedule":{schedule},"steps":[{{"kind":"agent_turn","instruction":"go"}}]{extra}}}"#
    ))
    .expect("json")
}

fn at(text: &str) -> i64 {
    parse_utc(text).expect("time")
}

#[test]
fn defaults_are_the_safer_ones() {
    let routine = model::parse(&body(r#"{"kind":"manual"}"#, ""), NOW).expect("routine");
    assert!(
        !routine.enabled,
        "a new routine is saved off until the person turns it on"
    );
    assert_eq!(routine.overlap, Overlap::QueueOne);
    assert_eq!(routine.retry.max_attempts, 3);
    assert_eq!(routine.retry.backoff_seconds, vec![30, 120, 600]);
    assert_eq!(routine.missed.policy, MissedPolicy::RunLatest);
    assert_eq!(routine.created_at, NOW);
}

#[test]
fn backoff_repeats_its_last_wait() {
    let routine = model::parse(&body(r#"{"kind":"manual"}"#, ""), NOW).expect("routine");
    assert_eq!(routine.retry.backoff_before(2), 30);
    assert_eq!(routine.retry.backoff_before(3), 120);
    assert_eq!(routine.retry.backoff_before(9), 600);
}

#[test]
fn every_counts_from_its_start_and_fires_only_the_latest_missed_time() {
    let schedule = r#"{"kind":"every","seconds":3600,"starts_at":"2030-01-01T00:00:00Z"}"#;
    let routine = model::parse(&body(schedule, ""), NOW).expect("routine");
    let due = timing::due(
        &routine,
        at("2029-12-31T23:00:00Z"),
        at("2030-01-01T05:10:00Z"),
    )
    .expect("due")
    .expect("something due");
    assert_eq!(due.latest, at("2030-01-01T05:00:00Z"));
    assert_eq!(due.missed, 5);
    assert_eq!(due.late_seconds, 600);
    assert!(
        timing::due(&routine, due.latest, at("2030-01-01T05:59:59Z"))
            .expect("due")
            .is_none()
    );
}

#[test]
fn cron_due_matches_the_assistant_scheduler() {
    let routine = model::parse(
        &body(
            r#"{"kind":"cron","expression":"0 9 * * *","timezone":"UTC"}"#,
            "",
        ),
        NOW,
    )
    .expect("routine");
    let due = timing::due(
        &routine,
        at("2030-01-01T00:00:00Z"),
        at("2030-01-03T09:05:00Z"),
    )
    .expect("due")
    .expect("due");
    assert_eq!(due.latest, at("2030-01-03T09:00:00Z"));
    assert_eq!(due.missed, 2);
}

#[test]
fn stagger_is_stable_and_within_its_bound() {
    let routine = model::parse(
        &body(
            r#"{"kind":"at","at":"2030-01-01T10:00:00Z"}"#,
            r#","stagger_seconds":300"#,
        ),
        NOW,
    )
    .expect("routine");
    let offset = timing::stagger_offset(&routine);
    assert!((0..=300).contains(&offset));
    assert_eq!(offset, timing::stagger_offset(&routine));
    let next = timing::upcoming(&routine, at(NOW), 3).expect("upcoming");
    assert_eq!(next, vec![at("2030-01-01T10:00:00Z") + offset]);
}

#[test]
fn the_missed_policy_decides_late_firings() {
    let late_limit = r#","missed":{"policy":"run_latest","late_limit_seconds":600}"#;
    let routine = model::parse(
        &body(r#"{"kind":"at","at":"2030-01-01T10:00:00Z"}"#, late_limit),
        NOW,
    )
    .expect("routine");
    let due = |late: i64| timing::Due {
        latest: 0,
        missed: 0,
        late_seconds: late,
    };
    assert_eq!(timing::verdict(&routine, &due(60)), Verdict::Fire);
    assert_eq!(timing::verdict(&routine, &due(500)), Verdict::Fire);
    assert_eq!(timing::verdict(&routine, &due(601)), Verdict::TooLate);
    let skip = model::parse(
        &body(
            r#"{"kind":"at","at":"2030-01-01T10:00:00Z"}"#,
            r#","missed":{"policy":"skip"}"#,
        ),
        NOW,
    )
    .expect("routine");
    assert_eq!(timing::verdict(&skip, &due(60)), Verdict::Fire);
    assert_eq!(timing::verdict(&skip, &due(500)), Verdict::TooLate);
}

#[test]
fn field_errors_name_the_field() {
    let cases = [
        (r#"{"kind":"every","seconds":5}"#, "", "schedule.seconds"),
        (r#"{"kind":"at","at":"tomorrow"}"#, "", "schedule.at"),
        (r#"{"kind":"manual","x":1}"#, "", "schedule.x"),
        (r#"{"kind":"manual"}"#, r#","overlap":"pile_up""#, "overlap"),
        (
            r#"{"kind":"manual"}"#,
            r#","retry":{"max_attempts":9}"#,
            "retry.max_attempts",
        ),
        (
            r#"{"kind":"manual"}"#,
            r#","stagger_seconds":7200"#,
            "stagger_seconds",
        ),
    ];
    for (schedule, extra, field) in cases {
        let error = model::parse(&body(schedule, extra), NOW).expect_err(field);
        assert_eq!(error.field, field, "{}", error.message);
    }
    let named = model::parse(&body(r#"{"kind":"manual"}"#, ""), NOW).expect("ok");
    assert_eq!(named.schedule, RoutineSchedule::Manual);
}
