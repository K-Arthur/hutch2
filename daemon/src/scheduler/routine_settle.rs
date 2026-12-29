//! Settles routine firings: what became of a started run, and whether a
//! failure goes back for another attempt.
//!
//! A failure is retried only when nothing it did can have reached the world:
//! the run never started, or it ended with no call that Hutch's gate allowed
//! and no tool that runs beyond a local read. Anything else ends as
//! `unknown` for the person to look at, never retried on its own.

use crate::json::Json;
use crate::routines::model::Routine;
use crate::routines::schedule_parse;
use crate::store::Store;

use super::clock::{format_utc, parse_utc};
use super::records;
use super::report::event as report_event;
use super::routine_records::{self, OpenFiring};
use super::routine_runner::{Attempt, append};
use super::run_bridge::ROUTINE_WAIT;

/// Tools ZeroClaw runs without asking (`provider/zeroclaw.rs` LOCAL_READS).
const LOCAL_READS: &[&str] = &[
    "file_read",
    "glob_search",
    "content_search",
    "memory_recall",
];

pub(super) fn settle(
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    now: &str,
) -> Result<Vec<Json>, String> {
    let mut events = Vec::new();
    for open in routine_records::open_firings(records, &routine.id) {
        if let Some(event) = settle_one(store, records, routine, &open, now)? {
            events.push(event);
        }
    }
    Ok(events)
}

struct Ending {
    run_state: String,
    completion: &'static str,
    side_effects_possible: bool,
    retryable: bool,
}

fn settle_one(
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    open: &OpenFiring,
    now: &str,
) -> Result<Option<Json>, String> {
    let ending = match &open.run_id {
        Some(run_id) => match run_ending(store, run_id)? {
            Some(ending) => ending,
            None => return Ok(None),
        },
        None if queue_expired(&open.at, now) => Ending {
            run_state: "not_started".to_string(),
            completion: "failed",
            side_effects_possible: false,
            retryable: true,
        },
        None => return Ok(None),
    };
    let current = schedule_parse::fingerprint(&routine.schedule);
    let retry = ending.retryable
        && routine.enabled
        && open.attempt < routine.retry.max_attempts
        && open.fingerprint == current;
    let mut entries = vec![
        ("routine_id", Json::string(&routine.id)),
        ("bot_id", Json::string(&routine.agent)),
        ("fingerprint", Json::string(&open.fingerprint)),
        ("firing", Json::string(&open.firing)),
        ("firing_id", Json::string(&open.firing_id)),
        ("attempt", Json::from(open.attempt)),
        ("scheduled_for", Json::string(&open.scheduled_for)),
        ("run_id", Json::from(open.run_id.clone())),
        ("run_state", Json::string(&ending.run_state)),
        ("completion_status", Json::string(ending.completion)),
        (
            "side_effects_possible",
            Json::from(ending.side_effects_possible),
        ),
        ("retry_scheduled", Json::from(retry)),
        ("finished_at", Json::string(now)),
    ];
    entries.push(("status", Json::string("finished")));
    append(
        store,
        records,
        records::ROUTINE_FINISHED,
        Json::object(entries),
    )?;
    if retry {
        schedule_retry(store, records, routine, open, now)?;
    }
    Ok(Some(report_event(
        "routine",
        &routine.id,
        ending.completion,
        open.run_id.as_deref(),
    )))
}

fn queue_expired(at: &str, now: &str) -> bool {
    match (parse_utc(at), parse_utc(now)) {
        (Ok(at), Ok(now)) => now - at > ROUTINE_WAIT as i64 + 60,
        _ => false,
    }
}

/// `None` while the run is still going.
fn run_ending(store: &Store, run_id: &str) -> Result<Option<Ending>, String> {
    if store.run_terminal(run_id) != Some(true) {
        return Ok(None);
    }
    let Some(detail) = store.run(run_id).map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    let state = detail.run.state;
    let side_effects_possible = detail.events.iter().any(reaches_out);
    let (completion, retryable) = match state {
        "completed" => ("succeeded", false),
        "cancelled" => ("failed", false),
        _ if side_effects_possible => ("unknown", false),
        _ => ("failed", true),
    };
    Ok(Some(Ending {
        run_state: state.to_string(),
        completion,
        side_effects_possible,
        retryable,
    }))
}

/// A record that shows the run may have changed something: a call the gate
/// allowed, an approval granted, or a tool that ran beyond a local read.
fn reaches_out(event: &Json) -> bool {
    let kind = event.get("type").and_then(Json::as_str).unwrap_or("");
    let payload = event.get("payload");
    let field = |path: &[&str]| {
        let mut value = payload;
        for key in path {
            value = value.and_then(|item| item.get(key));
        }
        value.and_then(Json::as_str)
    };
    match kind {
        "policy.decision" => field(&["decision", "decision"]) == Some("allow"),
        "approval.decided" => {
            field(&["decision"]).is_some_and(|value| value.starts_with("approve"))
        }
        "tool.executed" => field(&["tool_name"]).is_none_or(|tool| !LOCAL_READS.contains(&tool)),
        _ => false,
    }
}

fn schedule_retry(
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    open: &OpenFiring,
    now: &str,
) -> Result<(), String> {
    let next = open.attempt + 1;
    let wait = i64::from(routine.retry.backoff_before(next));
    let retry_at = format_utc(parse_utc(now)? + wait);
    let raw = Json::object(vec![
        ("routine_id", Json::string(&routine.id)),
        ("bot_id", Json::string(&routine.agent)),
        ("fingerprint", Json::string(&open.fingerprint)),
        ("firing", Json::string(&open.firing)),
        ("after_firing_id", Json::string(&open.firing_id)),
        ("scheduled_for", Json::string(&open.scheduled_for)),
        ("next_attempt", Json::from(next)),
        ("manual", Json::from(open.manual)),
        ("retry_at", Json::string(&retry_at)),
        ("status", Json::string("retrying")),
    ]);
    append(store, records, records::ROUTINE_RETRY, raw)
}

/// The run never started. A server-side refusal (5xx) is retried; a refusal
/// about the request itself is not.
pub(super) fn start_failed(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    status: u16,
    code: &str,
    message: &str,
) -> Result<Json, String> {
    let retry = status >= 500 && attempt.attempt < attempt.routine.retry.max_attempts;
    let mut entries = attempt.base("failed");
    entries.push(("http_status", Json::from(status)));
    entries.push(("code", Json::string(code)));
    entries.push(("message", Json::string(message)));
    entries.push(("retry_scheduled", Json::from(retry)));
    append(
        store,
        records,
        records::ROUTINE_FAILED,
        Json::object(entries),
    )?;
    if retry {
        let open = OpenFiring {
            firing: attempt.firing.clone(),
            firing_id: attempt.firing_id.clone(),
            attempt: attempt.attempt,
            scheduled_for: attempt.scheduled_for.clone(),
            fingerprint: attempt.fingerprint.clone(),
            run_id: None,
            at: attempt.now.to_string(),
            manual: attempt.manual,
        };
        schedule_retry(store, records, attempt.routine, &open, attempt.now)?;
    }
    Ok(report_event(
        "routine",
        &attempt.routine.id,
        "failed",
        Some(code),
    ))
}
