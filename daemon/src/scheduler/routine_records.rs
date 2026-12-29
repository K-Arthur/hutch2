//! Reads over the scheduler records a routine leaves: its cursor, a retry
//! that has come due, firings whose run has not been settled yet, and the
//! step progress/condition/alert state of a firing.
//!
//! Every routine record carries `routine_id`, `firing` (shared by all
//! attempts of one occurrence), `firing_id` (one attempt) and `attempt`.

use std::collections::HashSet;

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

pub(super) fn step_index_of(raw: &Json) -> u32 {
    raw.get("step_index").and_then(Json::as_u32).unwrap_or(0)
}

fn trigger_kind_of(raw: &Json) -> String {
    if let Some(kind) = text(raw, "trigger_kind") {
        return kind.to_string();
    }
    if raw.get("manual").and_then(Json::as_bool) == Some(true) {
        "manual".to_string()
    } else {
        "schedule".to_string()
    }
}

/// The latest occurrence this routine has dealt with under `fingerprint`, or
/// when it was armed; `None` means it has never been armed. Trigger firings
/// and runs by hand never move the schedule.
pub(super) fn cursor(records: &[Json], routine_id: &str, fingerprint: &str) -> Option<i64> {
    let mut cursor: Option<i64> = None;
    for record in of_routine(records, routine_id) {
        let Some(raw) = raw(record) else { continue };
        if text(raw, "fingerprint") != Some(fingerprint) || trigger_kind_of(raw) != "schedule" {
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

#[derive(Clone, Debug, PartialEq)]
pub(super) struct PendingRetry {
    pub firing: String,
    pub scheduled_for: String,
    pub attempt: u32,
    pub retry_at: i64,
    pub manual: bool,
    pub trigger_kind: String,
    pub trigger_event: Option<Json>,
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
                trigger_kind: trigger_kind_of(raw),
                trigger_event: raw.get("trigger_event").cloned().filter(not_null),
            })
        })
        .filter(|retry| retry.retry_at <= now && !taken(&retry.firing, retry.attempt))
        .min_by_key(|retry| retry.retry_at)
}

fn not_null(value: &Json) -> bool {
    !matches!(value, Json::Null)
}

/// An attempt that started and whose firing is not finished yet.
#[derive(Clone, Debug, PartialEq)]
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
    pub trigger_kind: String,
    pub trigger_event: Option<Json>,
}

pub(super) fn open_firings(records: &[Json], routine_id: &str) -> Vec<OpenFiring> {
    let mine = of_routine(records, routine_id);
    let finished: HashSet<String> = mine
        .iter()
        .filter(|record| {
            matches!(
                reason(record),
                records::ROUTINE_FINISHED
                    | records::ROUTINE_INTERRUPTED
                    | records::ROUTINE_FAILED
                    | records::ROUTINE_SKIPPED
            )
        })
        .filter_map(|record| {
            raw(record)
                .and_then(|raw| text(raw, "firing_id"))
                .map(str::to_string)
        })
        .collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for record in &mine {
        let record_reason = reason(record);
        if !matches!(
            record_reason,
            records::ROUTINE_ATTEMPT | records::ROUTINE_FIRED | records::ROUTINE_QUEUED
        ) {
            continue;
        }
        let Some(raw) = raw(record) else { continue };
        let Some(firing_id) = text(raw, "firing_id").map(str::to_string) else {
            continue;
        };
        if finished.contains(&firing_id) || !seen.insert(firing_id.clone()) {
            continue;
        }
        let run_id = text(raw, "run_id")
            .map(str::to_string)
            .or_else(|| any_run_id(&mine, &firing_id));
        out.push(OpenFiring {
            firing: text(raw, "firing").unwrap_or("").to_string(),
            firing_id,
            attempt: attempt_of(raw),
            scheduled_for: text(raw, "scheduled_for").unwrap_or("").to_string(),
            fingerprint: text(raw, "fingerprint").unwrap_or("").to_string(),
            run_id,
            at: text(raw, "evaluated_at")
                .or_else(|| text(raw, "started_at"))
                .unwrap_or("")
                .to_string(),
            manual: raw.get("manual").and_then(Json::as_bool) == Some(true),
            trigger_kind: trigger_kind_of(raw),
            trigger_event: raw.get("trigger_event").cloned().filter(not_null),
        });
    }
    out
}

/// The newest run id recorded for an attempt, if its run started.
pub(super) fn any_run_id(mine: &[&Json], firing_id: &str) -> Option<String> {
    let mut found = None;
    for record in mine {
        if reason(record) != records::ROUTINE_RUN {
            continue;
        }
        if raw(record).and_then(|raw| text(raw, "firing_id")) != Some(firing_id) {
            continue;
        }
        if let Some(run_id) = record
            .get("run_id")
            .and_then(Json::as_str)
            .or_else(|| raw(record).and_then(|raw| text(raw, "run_id")))
        {
            found = Some(run_id.to_string());
        }
    }
    found
}

/// The latest `routine step` raw record for one firing and step index.
pub(super) fn latest_step<'a>(
    records: &'a [Json],
    routine_id: &str,
    firing: &str,
    index: u32,
) -> Option<&'a Json> {
    let mut found = None;
    for record in scheduler_records(records) {
        if reason(record) != records::ROUTINE_STEP {
            continue;
        }
        let Some(raw) = raw(record) else { continue };
        if text(raw, "routine_id") != Some(routine_id)
            || text(raw, "firing") != Some(firing)
            || step_index_of(raw) != index
        {
            continue;
        }
        found = Some(raw);
    }
    found
}

pub(super) fn step_status<'a>(
    records: &'a [Json],
    routine_id: &str,
    firing: &str,
    index: u32,
) -> Option<&'a str> {
    latest_step(records, routine_id, firing, index).and_then(|raw| text(raw, "status"))
}

pub(super) fn step_is_complete(
    records: &[Json],
    routine_id: &str,
    firing: &str,
    index: u32,
) -> bool {
    matches!(
        step_status(records, routine_id, firing, index),
        Some("done" | "skipped")
    )
}

/// The run id for one step's agent attempt, from its step record or the
/// run-scoped `routine run` record written when a queued turn started.
pub(super) fn step_run_id(
    records: &[Json],
    routine_id: &str,
    firing_id: &str,
    index: u32,
) -> Option<String> {
    let mut found = None;
    for record in of_routine(records, routine_id) {
        let Some(raw) = raw(record) else { continue };
        if text(raw, "firing_id") != Some(firing_id) || step_index_of(raw) != index {
            continue;
        }
        if reason(record) == records::ROUTINE_RUN {
            if let Some(run_id) = record
                .get("run_id")
                .and_then(Json::as_str)
                .or_else(|| text(raw, "run_id"))
            {
                found = Some(run_id.to_string());
            }
        } else if reason(record) == records::ROUTINE_STEP
            && let Some(run_id) = text(raw, "run_id")
        {
            found = Some(run_id.to_string());
        }
    }
    found
}

/// The last SHA-256 of a page a `page_changed` condition saw for this routine.
pub(super) fn last_page_digest(records: &[Json], routine_id: &str, url: &str) -> Option<String> {
    let mut found = None;
    for record in of_routine(records, routine_id) {
        if reason(record) != records::ROUTINE_STEP {
            continue;
        }
        let Some(raw) = raw(record) else { continue };
        if text(raw, "check") == Some("page_changed")
            && text(raw, "url") == Some(url)
            && let Some(digest) = text(raw, "body_sha256")
        {
            found = Some(digest.to_string());
        }
    }
    found
}

/// Whether any earlier step of this firing completed with a world effect grab.
pub(super) fn prior_side_effects(
    records: &[Json],
    routine_id: &str,
    firing: &str,
    before: u32,
) -> bool {
    of_routine(records, routine_id).into_iter().any(|record| {
        if reason(record) != records::ROUTINE_STEP {
            return false;
        }
        let Some(raw) = raw(record) else { return false };
        text(raw, "firing") == Some(firing)
            && step_index_of(raw) < before
            && text(raw, "status") == Some("done")
            && raw.get("side_effects_possible").and_then(Json::as_bool) == Some(true)
    })
}

/// Consecutive terminal failed/unknown attempts, not counting retry attempts
/// that are still waiting for another try.
pub(super) fn failure_streak(records: &[Json], routine_id: &str) -> u32 {
    let mut streak = 0u32;
    for record in of_routine(records, routine_id) {
        let record_reason = reason(record);
        let Some(raw) = raw(record) else { continue };
        match record_reason {
            records::ROUTINE_FINISHED => {
                let completion = text(raw, "completion_status").unwrap_or("");
                let retrying = raw.get("retry_scheduled").and_then(Json::as_bool) == Some(true);
                match completion {
                    "succeeded" | "skipped" => streak = 0,
                    "failed" | "unknown" if !retrying => streak = streak.saturating_add(1),
                    _ => {}
                }
            }
            records::ROUTINE_INTERRUPTED => streak = streak.saturating_add(1),
            records::ROUTINE_FAILED => {
                let retrying = raw.get("retry_scheduled").and_then(Json::as_bool) == Some(true);
                if !retrying {
                    streak = streak.saturating_add(1);
                }
            }
            _ => {}
        }
    }
    streak
}

pub(super) fn last_alert_at(records: &[Json], routine_id: &str) -> Option<i64> {
    let mut found = None;
    for record in of_routine(records, routine_id) {
        if reason(record) != records::ROUTINE_ALERT {
            continue;
        }
        if let Some(at) = raw(record)
            .and_then(|raw| text(raw, "alerted_at"))
            .and_then(|at| parse_utc(at).ok())
        {
            found = Some(at);
        }
    }
    found
}
