//! Reads over the scheduler records a routine leaves: its cursor, a retry
//! that has come due, and firings whose run has not been settled yet.
//!
//! Every routine record carries `routine_id`, `firing` (shared by all
//! attempts of one occurrence), `firing_id` (one attempt) and `attempt`.

use crate::json::Json;

use super::clock::parse_utc;
use super::records::{self, raw, scheduler_records, text};

pub(super) fn of_routine<'a>(records: &'a [Json], routine_id: &str) -> Vec<&'a Json> {
    scheduler_records(records)
        .into_iter()
        .filter(|record| raw(record).and_then(|raw| text(raw, "routine_id")) == Some(routine_id))
        .collect()
}

fn reason(record: &Json) -> &str {
    record.get("reason").and_then(Json::as_str).unwrap_or("")
}

fn attempt_of(raw: &Json) -> u32 {
    raw.get("attempt").and_then(Json::as_u32).unwrap_or(1)
}

/// The latest occurrence this routine has dealt with under `fingerprint`, or
/// when it was armed; `None` means it has never been armed.
pub(super) fn cursor(records: &[Json], routine_id: &str, fingerprint: &str) -> Option<i64> {
    let mut cursor: Option<i64> = None;
    for record in of_routine(records, routine_id) {
        let Some(raw) = raw(record) else { continue };
        // A run the person started by hand does not move the schedule.
        if text(raw, "fingerprint") != Some(fingerprint)
            || raw.get("manual").and_then(Json::as_bool) == Some(true)
        {
            continue;
        }
        let stamp = match reason(record) {
            records::ROUTINE_ARMED => text(raw, "armed_at"),
            records::ROUTINE_ATTEMPT
            | records::ROUTINE_FIRED
            | records::ROUTINE_QUEUED
            | records::ROUTINE_SKIPPED
            | records::ROUTINE_FAILED
            | records::ROUTINE_INTERRUPTED => text(raw, "scheduled_for"),
            _ => None,
        };
        if let Some(stamp) = stamp.and_then(|value| parse_utc(value).ok()) {
            cursor = Some(cursor.map_or(stamp, |current| current.max(stamp)));
        }
    }
    cursor
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PendingRetry {
    pub firing: String,
    pub scheduled_for: String,
    pub attempt: u32,
    pub retry_at: i64,
    pub manual: bool,
}

/// A retry whose time has come and that no attempt has taken up yet.
pub(super) fn due_retry(
    records: &[Json],
    routine_id: &str,
    fingerprint: &str,
    now: i64,
) -> Option<PendingRetry> {
    let mine = of_routine(records, routine_id);
    let taken = |firing: &str, attempt: u32| {
        mine.iter().any(|record| {
            matches!(
                reason(record),
                records::ROUTINE_ATTEMPT | records::ROUTINE_SKIPPED
            ) && raw(record).is_some_and(|raw| {
                text(raw, "firing") == Some(firing) && attempt_of(raw) == attempt
            })
        })
    };
    mine.iter()
        .filter(|record| reason(record) == records::ROUTINE_RETRY)
        .filter_map(|record| raw(record))
        .filter(|raw| text(raw, "fingerprint") == Some(fingerprint))
        .filter_map(|raw| {
            Some(PendingRetry {
                firing: text(raw, "firing")?.to_string(),
                scheduled_for: text(raw, "scheduled_for")?.to_string(),
                attempt: raw.get("next_attempt").and_then(Json::as_u32)?,
                retry_at: parse_utc(text(raw, "retry_at")?).ok()?,
                manual: raw.get("manual").and_then(Json::as_bool) == Some(true),
            })
        })
        .filter(|retry| retry.retry_at <= now && !taken(&retry.firing, retry.attempt))
        .min_by_key(|retry| retry.retry_at)
}

/// An attempt that started or queued a run whose end is not recorded yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OpenFiring {
    pub firing: String,
    pub firing_id: String,
    pub attempt: u32,
    pub scheduled_for: String,
    pub fingerprint: String,
    pub run_id: Option<String>,
    /// When the attempt started or queued its run.
    pub at: String,
    pub manual: bool,
}

pub(super) fn open_firings(records: &[Json], routine_id: &str) -> Vec<OpenFiring> {
    let mine = of_routine(records, routine_id);
    let finished = |firing_id: &str| {
        mine.iter().any(|record| {
            reason(record) == records::ROUTINE_FINISHED
                && raw(record).and_then(|raw| text(raw, "firing_id")) == Some(firing_id)
        })
    };
    let started_run = |firing_id: &str| {
        mine.iter()
            .filter(|record| reason(record) == records::ROUTINE_RUN)
            .filter(|record| raw(record).and_then(|raw| text(raw, "firing_id")) == Some(firing_id))
            .find_map(|record| {
                record
                    .get("run_id")
                    .and_then(Json::as_str)
                    .map(str::to_string)
            })
    };
    mine.iter()
        .filter(|record| {
            matches!(
                reason(record),
                records::ROUTINE_FIRED | records::ROUTINE_QUEUED
            )
        })
        .filter_map(|record| raw(record))
        .filter_map(|raw| {
            let firing_id = text(raw, "firing_id")?.to_string();
            if finished(&firing_id) {
                return None;
            }
            let run_id = text(raw, "run_id")
                .map(str::to_string)
                .or_else(|| started_run(&firing_id));
            Some(OpenFiring {
                firing: text(raw, "firing")?.to_string(),
                attempt: attempt_of(raw),
                scheduled_for: text(raw, "scheduled_for").unwrap_or("").to_string(),
                fingerprint: text(raw, "fingerprint").unwrap_or("").to_string(),
                at: text(raw, "evaluated_at").unwrap_or("").to_string(),
                manual: raw.get("manual").and_then(Json::as_bool) == Some(true),
                firing_id,
                run_id,
            })
        })
        .collect()
}
