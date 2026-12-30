//! Fires routines from the same tick as assistant schedules, with the same
//! records, the same pause gate and the same routine conversation per agent.
//!
//! One pass per routine: settle firings whose current step has progressed,
//! then fire a retry that has come due, a due schedule occurrence, or a
//! webhook/watcher trigger.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;
use crate::routines::model::{Overlap, Routine};
use crate::routines::{schedule_parse, store as routine_store, timing};
use crate::store::Store;

use super::clock::format_utc;
use super::pause_gate;
use super::records::{self, SCHEDULER_SESSION, SCHEDULER_SOURCE};
use super::report::event as report_event;
use super::routine_records::{self, PendingRetry};
use super::routine_settle;
use super::routine_steps;
use super::run_bridge;

/// One attempt of one occurrence of a routine.
pub(super) struct Attempt<'a> {
    pub routine: &'a Routine,
    pub fingerprint: String,
    pub firing: String,
    pub firing_id: String,
    pub attempt: u32,
    pub scheduled_for: String,
    pub now: &'a str,
    pub manual: bool,
    pub trigger_kind: String,
    pub trigger_event: Option<Json>,
}

impl Attempt<'_> {
    pub(super) fn base(&self, status: &str) -> Vec<(&'static str, Json)> {
        let mut entries = vec![
            ("routine_id", Json::string(&self.routine.id)),
            ("bot_id", Json::string(&self.routine.agent)),
            ("fingerprint", Json::string(&self.fingerprint)),
            ("firing", Json::string(&self.firing)),
            ("firing_id", Json::string(&self.firing_id)),
            ("attempt", Json::from(self.attempt)),
            ("max_attempts", Json::from(self.routine.retry.max_attempts)),
            ("scheduled_for", Json::string(&self.scheduled_for)),
            ("manual", Json::from(self.manual)),
            ("trigger_kind", Json::string(&self.trigger_kind)),
            ("evaluated_at", Json::string(self.now)),
            ("status", Json::string(status)),
        ];
        if let Some(event) = &self.trigger_event {
            entries.push(("trigger_event", event.clone()));
        }
        entries
    }
}

pub(crate) fn process(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    now: &str,
    now_epoch: i64,
) -> Result<Vec<Json>, String> {
    let routines = match routine_store::list(&state.app_data) {
        Ok(routines) => routines,
        Err(error) => {
            eprintln!("hutch scheduler: routines not read, none fire this tick: {error}");
            return Ok(Vec::new());
        }
    };
    let mut events = Vec::new();
    for routine in &routines {
        match process_one(state, store, records, routine, now, now_epoch) {
            Ok(mut found) => events.append(&mut found),
            Err(error) => {
                eprintln!(
                    "hutch scheduler: routine {} did not run: {error}",
                    routine.id
                );
            }
        }
    }
    Ok(events)
}

fn process_one(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    now: &str,
    now_epoch: i64,
) -> Result<Vec<Json>, String> {
    let mut events = routine_settle::settle(state, store, records, routine, now)?;
    if let Some(event) = fire_due(state, store, records, routine, now, now_epoch)? {
        events.push(event);
    }
    Ok(events)
}

fn fire_due(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    now: &str,
    now_epoch: i64,
) -> Result<Option<Json>, String> {
    if !routine.enabled {
        return Ok(None);
    }
    let fingerprint = schedule_parse::fingerprint(&routine.schedule);
    let cursor = match routine_records::cursor(records, &routine.id, &fingerprint) {
        Some(cursor) => cursor,
        None => arm(store, records, routine, &fingerprint, now, now_epoch)?,
    };
    if let Some(retry) = routine_records::due_retry(records, &routine.id, &fingerprint, now_epoch) {
        let attempt = retry_attempt(routine, &fingerprint, retry, now);
        return start(state, store, records, &attempt).map(Some);
    }
    let Some(due) = timing::due(routine, cursor, now_epoch)? else {
        return Ok(None);
    };
    let scheduled_for = format_utc(due.latest);
    let firing = records::next_firing_id("routine", &format!("{}-{}", routine.id, due.latest));
    let attempt = Attempt {
        routine,
        fingerprint,
        firing_id: firing.clone(),
        firing,
        attempt: 1,
        scheduled_for,
        now,
        manual: false,
        trigger_kind: "schedule".to_string(),
        trigger_event: None,
    };
    if timing::verdict(routine, &due) == timing::Verdict::TooLate {
        let detail = format!("{} s late, past the routine's late limit", due.late_seconds);
        return skip(store, records, &attempt, "outside_late_limit", &detail).map(Some);
    }
    start(state, store, records, &attempt).map(Some)
}

fn retry_attempt<'a>(
    routine: &'a Routine,
    fingerprint: &str,
    retry: PendingRetry,
    now: &'a str,
) -> Attempt<'a> {
    Attempt {
        routine,
        fingerprint: fingerprint.to_string(),
        firing_id: records::next_firing_id("routine", &format!("{}-retry", routine.id)),
        firing: retry.firing,
        attempt: retry.attempt,
        scheduled_for: retry.scheduled_for,
        now,
        manual: retry.manual,
        trigger_kind: retry.trigger_kind,
        trigger_event: retry.trigger_event,
    }
}

/// Fires a routine now at the person's request, whatever its schedule, under
/// the same gate, overlap rule and records as a scheduled firing. The caller
/// holds `scheduler_guard` so a replayed request cannot start a second run.
pub(crate) fn run_now(state: &Arc<ChannelState>, routine: &Routine) -> Result<Json, String> {
    let store = state.ingest.store().clone();
    let mut records = store.scheduler_records();
    let now = crate::time::now_rfc3339();
    let firing = records::next_firing_id("routine", &format!("{}-manual", routine.id));
    let attempt = Attempt {
        routine,
        fingerprint: schedule_parse::fingerprint(&routine.schedule),
        firing_id: firing.clone(),
        firing,
        attempt: 1,
        scheduled_for: now.clone(),
        now: &now,
        manual: true,
        trigger_kind: "manual".to_string(),
        trigger_event: None,
    };
    start(state, &store, &mut records, &attempt)
}

/// Fires a routine from a webhook or watcher event. The caller holds the
/// scheduler lock and has already authenticated the event.
pub(super) fn trigger_fire(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    kind: &str,
    event: Json,
    now: &str,
) -> Result<Json, String> {
    let firing = records::next_firing_id("routine", &format!("{}-{}", routine.id, kind));
    let attempt = Attempt {
        routine,
        fingerprint: schedule_parse::fingerprint(&routine.schedule),
        firing_id: firing.clone(),
        firing,
        attempt: 1,
        scheduled_for: now.to_string(),
        now,
        manual: false,
        trigger_kind: kind.to_string(),
        trigger_event: Some(event),
    };
    let mut triggered = attempt.base("triggered");
    triggered.push(("triggered_at", Json::string(now)));
    append(
        store,
        records,
        records::ROUTINE_TRIGGER,
        Json::object(triggered),
    )?;
    if !routine.enabled {
        return skip(store, records, &attempt, "disabled", "the routine is off");
    }
    start(state, store, records, &attempt)
}

/// Arms a routine from the moment its schedule was saved, so occurrences
/// after that moment fire even when the first tick comes later; returns the
/// cursor.
fn arm(
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    fingerprint: &str,
    now: &str,
    now_epoch: i64,
) -> Result<i64, String> {
    let saved = super::clock::parse_utc(&routine.updated_at).unwrap_or(now_epoch);
    let armed = saved.min(now_epoch);
    let raw = Json::object(vec![
        ("routine_id", Json::string(&routine.id)),
        ("bot_id", Json::string(&routine.agent)),
        ("fingerprint", Json::string(fingerprint)),
        ("armed_at", Json::string(format_utc(armed))),
        ("evaluated_at", Json::string(now)),
        ("status", Json::string("armed")),
    ]);
    append(store, records, records::ROUTINE_ARMED, raw)?;
    Ok(armed)
}

pub(super) fn append(
    store: &Store,
    records: &mut Vec<Json>,
    reason: &str,
    raw: Json,
) -> Result<(), String> {
    let stored = records::append(store, SCHEDULER_SESSION, SCHEDULER_SOURCE, reason, raw)?;
    records.push(stored);
    Ok(())
}

pub(super) fn skip(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    reason: &str,
    detail: &str,
) -> Result<Json, String> {
    let mut entries = attempt.base("skipped");
    entries.push(("reason", Json::string(reason)));
    entries.push(("detail", Json::string(detail)));
    append(
        store,
        records,
        records::ROUTINE_SKIPPED,
        Json::object(entries),
    )?;
    Ok(report_event(
        "routine",
        &attempt.routine.id,
        "skipped",
        Some(reason),
    ))
}

/// Why an agent step may not start now, if anything stops it.
pub(super) fn hold_reason(
    state: &Arc<ChannelState>,
    attempt: &Attempt<'_>,
) -> Result<Option<(&'static str, String)>, String> {
    let agent = &attempt.routine.agent;
    if crate::bots::config::load_optional(&state.app_data, agent)?.is_none() {
        return Ok(Some((
            "unknown_agent",
            "the routine's agent does not exist".to_string(),
        )));
    }
    if let Some(reason) = pause_gate::skip_reason(&state.app_data, agent) {
        return Ok(Some((
            reason,
            "the agent is paused or archived".to_string(),
        )));
    }
    if let Some(turn_id) = run_bridge::waiting_turn(state, agent)? {
        return Ok(Some(("already_queued", format!("queued as {turn_id}"))));
    }
    if attempt.routine.overlap == Overlap::Skip && run_bridge::agent_busy(state, agent)? {
        let detail = "the agent is answering something else".to_string();
        return Ok(Some(("agent_busy", detail)));
    }
    Ok(None)
}

fn start(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
) -> Result<Json, String> {
    let starting = Json::object(attempt.base("starting"));
    append(store, records, records::ROUTINE_ATTEMPT, starting)?;
    match routine_steps::advance(state, store, records, attempt)? {
        Some(event) => Ok(event),
        None => Ok(report_event(
            "routine",
            &attempt.routine.id,
            "waiting",
            None,
        )),
    }
}

/// The audit record for a routine change made through `/v1/routines`.
pub(crate) fn record_change(
    state: &Arc<ChannelState>,
    routine_id: &str,
    change: &str,
    definition: &Json,
) -> Result<(), String> {
    let raw = Json::object(vec![
        ("routine_id", Json::string(routine_id)),
        ("change", Json::string(change)),
        ("definition", definition.clone()),
        ("changed_at", Json::string(crate::time::now_rfc3339())),
    ]);
    records::append(
        state.ingest.store(),
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::ROUTINE_CHANGED,
        raw,
    )
    .map(|_| ())
}
