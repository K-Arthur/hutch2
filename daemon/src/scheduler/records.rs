use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::Json;
use crate::store::Store;

use super::clock::parse_utc;

pub const SCHEDULER_SOURCE: &str = "hutch:scheduler";
pub const SCHEDULER_SESSION: &str = "scheduler";
pub const DIGEST_SOURCE: &str = "hutch:digest";
pub const DIGEST_SESSION: &str = "digest";
pub const SCHEDULE_ARMED: &str = "schedule armed";
pub const SCHEDULE_ATTEMPT: &str = "schedule attempt";
pub const SCHEDULE_FIRED: &str = "schedule fired";
pub const SCHEDULE_QUEUED: &str = "schedule queued";
pub const SCHEDULE_SKIPPED: &str = "schedule skipped";
pub const SCHEDULE_FAILED: &str = "schedule failed";
pub const SCHEDULE_INTERRUPTED: &str = "schedule interrupted";
pub const TRIGGER_ARMED: &str = "trigger armed";
pub const TRIGGER_ATTEMPT: &str = "trigger attempt";
pub const TRIGGER_FIRED: &str = "trigger fired";
pub const TRIGGER_QUEUED: &str = "trigger queued";
pub const TRIGGER_SKIPPED: &str = "trigger skipped";
pub const TRIGGER_FAILED: &str = "trigger failed";
pub const TRIGGER_INTERRUPTED: &str = "trigger interrupted";
pub const ROUTINE_ARMED: &str = "routine armed";
pub const ROUTINE_ATTEMPT: &str = "routine attempt";
pub const ROUTINE_FIRED: &str = "routine fired";
pub const ROUTINE_QUEUED: &str = "routine queued";
pub const ROUTINE_SKIPPED: &str = "routine skipped";
pub const ROUTINE_FAILED: &str = "routine failed";
pub const ROUTINE_INTERRUPTED: &str = "routine interrupted";
pub const ROUTINE_RETRY: &str = "routine retry scheduled";
pub const ROUTINE_FINISHED: &str = "routine finished";
/// One step's progress within a routine attempt.
pub const ROUTINE_STEP: &str = "routine step";
/// One delivery of a routine notification or failure alert.
pub const ROUTINE_DELIVERY: &str = "routine delivery";
/// A routine crossed its failure-alert threshold.
pub const ROUTINE_ALERT: &str = "routine failure alert";
/// A webhook or watcher trigger fired a routine.
pub const ROUTINE_TRIGGER: &str = "routine trigger";
/// Recorded on the run itself when a routine firing's run starts.
pub const ROUTINE_RUN: &str = "routine run";
/// A person created, changed, enabled, disabled or deleted a routine.
pub const ROUTINE_CHANGED: &str = "routine changed";
/// One inbound webhook call: accepted, a duplicate, or why it was refused.
pub const WEBHOOK_DELIVERY: &str = "webhook delivery";
pub const DIGEST_ARMED: &str = "digest armed";
pub const DIGEST_PRODUCED: &str = "morning digest";
pub const BRIEF_SOURCE: &str = "hutch:brief";
pub const BRIEF_SESSION: &str = "brief";
pub const BRIEF_ARMED: &str = "brief armed";
pub const BRIEF_PRODUCED: &str = "morning brief";

static FIRING_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn append(
    store: &Store,
    session: &str,
    source: &str,
    reason: &str,
    raw: Json,
) -> Result<Json, String> {
    store
        .append_session_unmapped(session, source, reason, raw)
        .map_err(|error| error.to_string())
}

pub fn scheduler_records(records: &[Json]) -> Vec<&Json> {
    records
        .iter()
        .filter(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some(SCHEDULER_SOURCE)
        })
        .collect()
}

pub fn digest_records(records: &[Json]) -> Vec<&Json> {
    records
        .iter()
        .filter(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some(DIGEST_SOURCE)
                && record.get("reason").and_then(Json::as_str) == Some(DIGEST_PRODUCED)
        })
        .collect()
}

pub fn raw(record: &Json) -> Option<&Json> {
    record.get("raw")
}

pub fn text<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Json::as_str)
}

pub fn store_seq(record: &Json) -> u64 {
    record.get("store_seq").and_then(Json::as_u64).unwrap_or(0)
}

pub fn next_firing_id(prefix: &str, at: &str) -> String {
    let counter = FIRING_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("{prefix}:{at}:{}-{counter}", crate::time::unix_millis())
}

pub fn schedule_cursor(records: &[Json], bot_id: &str, fingerprint: &str) -> Option<i64> {
    let mut cursor: Option<i64> = None;
    for record in scheduler_records(records) {
        let Some(raw) = raw(record) else {
            continue;
        };
        if text(raw, "bot_id") != Some(bot_id) || text(raw, "fingerprint") != Some(fingerprint) {
            continue;
        }
        let reason = record.get("reason").and_then(Json::as_str).unwrap_or("");
        let stamp = match reason {
            SCHEDULE_ARMED => raw.get("armed_at").and_then(Json::as_str),
            SCHEDULE_ATTEMPT | SCHEDULE_FIRED | SCHEDULE_QUEUED | SCHEDULE_SKIPPED
            | SCHEDULE_FAILED | SCHEDULE_INTERRUPTED => {
                raw.get("scheduled_for").and_then(Json::as_str)
            }
            _ => None,
        };
        if let Some(stamp) = stamp.and_then(|value| parse_utc(value).ok()) {
            cursor = Some(cursor.map_or(stamp, |current| current.max(stamp)));
        }
    }
    cursor
}

pub fn trigger_observed(records: &[Json], trigger_key: &str, fingerprint: &str) -> Option<String> {
    let mut observed = None;
    for record in scheduler_records(records) {
        let Some(raw) = raw(record) else {
            continue;
        };
        if text(raw, "trigger_key") != Some(trigger_key)
            || text(raw, "trigger_fingerprint") != Some(fingerprint)
        {
            continue;
        }
        if let Some(value) = raw.get("observed") {
            observed = Some(value.to_string());
        }
    }
    observed
}

pub fn digest_cursor(records: &[Json]) -> Option<i64> {
    let mut cursor: Option<i64> = None;
    for record in digest_records(records) {
        let scheduled = raw(record)
            .and_then(|raw| raw.get("scheduled_for"))
            .and_then(Json::as_str)
            .and_then(|value| parse_utc(value).ok());
        if let Some(stamp) = scheduled {
            cursor = Some(cursor.map_or(stamp, |current| current.max(stamp)));
        }
    }
    for record in scheduler_records(records) {
        let Some(raw) = raw(record) else {
            continue;
        };
        if record.get("reason").and_then(Json::as_str) != Some(DIGEST_ARMED) {
            continue;
        }
        if let Some(stamp) = raw
            .get("armed_at")
            .and_then(Json::as_str)
            .and_then(|value| parse_utc(value).ok())
        {
            cursor = Some(cursor.map_or(stamp, |current| current.max(stamp)));
        }
    }
    cursor
}

pub fn brief_records(records: &[Json]) -> Vec<&Json> {
    records
        .iter()
        .filter(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some(BRIEF_SOURCE)
                && record.get("reason").and_then(Json::as_str) == Some(BRIEF_PRODUCED)
        })
        .collect()
}

pub fn brief_cursor(records: &[Json]) -> Option<i64> {
    let mut cursor: Option<i64> = None;
    for record in brief_records(records) {
        let scheduled = raw(record)
            .and_then(|raw| raw.get("scheduled_for"))
            .and_then(Json::as_str)
            .and_then(|value| parse_utc(value).ok());
        if let Some(stamp) = scheduled {
            cursor = Some(cursor.map_or(stamp, |current| current.max(stamp)));
        }
    }
    for record in scheduler_records(records) {
        if record.get("reason").and_then(Json::as_str) != Some(BRIEF_ARMED) {
            continue;
        }
        if let Some(stamp) = raw(record)
            .and_then(|raw| raw.get("armed_at"))
            .and_then(Json::as_str)
            .and_then(|value| parse_utc(value).ok())
        {
            cursor = Some(cursor.map_or(stamp, |current| current.max(stamp)));
        }
    }
    cursor
}

pub fn reconcile_attempts(store: &Store, records: &mut Vec<Json>, now: &str) -> Result<(), String> {
    let resolved = outcomes(records);
    let attempts: Vec<(String, Json)> = scheduler_records(records)
        .into_iter()
        .filter_map(|record| {
            let reason = record.get("reason").and_then(Json::as_str)?;
            let raw = raw(record)?.clone();
            let firing_id = text(&raw, "firing_id")?.to_string();
            if reason == SCHEDULE_ATTEMPT || reason == TRIGGER_ATTEMPT || reason == ROUTINE_ATTEMPT
            {
                (!resolved.contains(&firing_id)).then_some((reason.to_string(), raw))
            } else {
                None
            }
        })
        .collect();
    for (reason, attempt) in attempts {
        let interrupted = interrupt_record(&reason, &attempt, now);
        let record_reason = match reason.as_str() {
            SCHEDULE_ATTEMPT => SCHEDULE_INTERRUPTED,
            ROUTINE_ATTEMPT => ROUTINE_INTERRUPTED,
            _ => TRIGGER_INTERRUPTED,
        };
        let stored = append(
            store,
            SCHEDULER_SESSION,
            SCHEDULER_SOURCE,
            record_reason,
            interrupted,
        )?;
        records.push(stored);
    }
    Ok(())
}

fn interrupt_record(attempt_reason: &str, attempt: &Json, now: &str) -> Json {
    let mut entries = match attempt {
        Json::Object(entries) => entries.clone(),
        _ => Vec::new(),
    };
    set(&mut entries, "status", Json::string("interrupted"));
    set(
        &mut entries,
        "outcome_reason",
        Json::string("daemon stopped before the attempt finished"),
    );
    set(&mut entries, "interrupted_at", Json::string(now));
    set(
        &mut entries,
        "attempt_kind",
        Json::string(match attempt_reason {
            SCHEDULE_ATTEMPT => "schedule",
            ROUTINE_ATTEMPT => "routine",
            _ => "trigger",
        }),
    );
    Json::Object(entries)
}

fn set(entries: &mut Vec<(String, Json)>, key: &str, value: Json) {
    if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
        entry.1 = value;
    } else {
        entries.push((key.to_string(), value));
    }
}

fn outcomes(records: &[Json]) -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    for record in scheduler_records(records) {
        let reason = record.get("reason").and_then(Json::as_str).unwrap_or("");
        let outcome = matches!(
            reason,
            SCHEDULE_FIRED
                | SCHEDULE_QUEUED
                | SCHEDULE_SKIPPED
                | SCHEDULE_FAILED
                | SCHEDULE_INTERRUPTED
                | TRIGGER_FIRED
                | TRIGGER_QUEUED
                | TRIGGER_SKIPPED
                | TRIGGER_FAILED
                | TRIGGER_INTERRUPTED
                | ROUTINE_FIRED
                | ROUTINE_QUEUED
                | ROUTINE_SKIPPED
                | ROUTINE_FAILED
                | ROUTINE_INTERRUPTED
                | ROUTINE_STEP
                | ROUTINE_FINISHED
        );
        if !outcome {
            continue;
        }
        if let Some(firing_id) = raw(record).and_then(|raw| text(raw, "firing_id")) {
            set.insert(firing_id.to_string());
        }
    }
    set
}
