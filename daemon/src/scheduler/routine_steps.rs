//! The routine step machine: asks an agent, waits, evaluates a typed
//! page-change condition, notifies the routine's targets, and settles the
//! attempt with the same never-blind-retry rule as single-step routines.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;
use crate::routines::model::{Routine, Step};
use crate::routines::schedule_parse;
use crate::store::Store;

use super::clock::parse_utc;
use super::records;
use super::report::event as report_event;
use super::routine_actions;
use super::routine_agent;
use super::routine_notify;
use super::routine_records::{self, OpenFiring};
use super::routine_recovery;
use super::routine_runner::{self, Attempt};
use super::routine_settle;

pub(super) enum Flow {
    Continue,
    Stop(Option<Json>),
}

pub(super) fn settle(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    now: &str,
) -> Result<Vec<Json>, String> {
    let mut events = Vec::new();
    let open = routine_records::open_firings(records, &routine.id);
    for firing in open {
        let attempt = Attempt {
            routine,
            fingerprint: firing.fingerprint.clone(),
            firing: firing.firing.clone(),
            firing_id: firing.firing_id.clone(),
            attempt: firing.attempt,
            scheduled_for: firing.scheduled_for.clone(),
            now,
            manual: firing.manual,
            trigger_kind: firing.trigger_kind.clone(),
            trigger_event: firing.trigger_event.clone(),
        };
        if let Some(event) = advance(state, store, records, &attempt)? {
            events.push(event);
        }
    }
    Ok(events)
}

pub(super) fn advance(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
) -> Result<Option<Json>, String> {
    let now_epoch = parse_utc(attempt.now)?;
    let limit = attempt.routine.steps.len() + 2;
    for _ in 0..limit {
        let Some(index) = next_step(records, attempt) else {
            return finish_success(state, store, records, attempt).map(Some);
        };
        let flow = match &attempt.routine.steps[index] {
            Step::AgentTurn { .. } => {
                routine_agent::agent_step(state, store, records, attempt, index)?
            }
            Step::Wait { seconds } => {
                routine_actions::wait_step(store, records, attempt, index, *seconds, now_epoch)?
            }
            Step::Condition { url } => {
                routine_actions::condition_step(state, store, records, attempt, index, url)?
            }
            Step::Notify { text } => routine_actions::notify_step(
                state,
                store,
                records,
                attempt,
                index,
                text.as_deref(),
            )?,
        };
        if let Flow::Stop(event) = flow {
            return Ok(event);
        }
    }
    Err(format!(
        "routine {} steps did not settle",
        attempt.routine.id
    ))
}

fn next_step(records: &[Json], attempt: &Attempt<'_>) -> Option<usize> {
    (0..attempt.routine.steps.len()).find(|index| {
        !routine_records::step_is_complete(
            records,
            &attempt.routine.id,
            &attempt.firing,
            *index as u32,
        )
    })
}

pub(super) fn write_step(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    status: &str,
    extra: Vec<(&'static str, Json)>,
) -> Result<(), String> {
    let step = &attempt.routine.steps[index];
    let mut entries = attempt.base(status);
    entries.push(("step_index", Json::from(index as u32)));
    entries.push(("step_kind", Json::string(step.kind())));
    entries.push(("label", Json::string(step.label())));
    entries.extend(extra);
    routine_runner::append(store, records, records::ROUTINE_STEP, Json::object(entries))
}

pub(super) fn previous_step_field(latest: &Option<Json>, key: &str) -> Option<String> {
    latest
        .as_ref()
        .and_then(|raw| raw.get(key))
        .and_then(Json::as_str)
        .map(str::to_string)
}

fn finish_success(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
) -> Result<Json, String> {
    let run_id = routine_actions::last_agent_run(records, &attempt.routine.id, &attempt.firing);
    let run_state = run_id
        .as_deref()
        .and_then(|id| store.run(id).ok().flatten())
        .map(|detail| detail.run.state.to_string())
        .unwrap_or_else(|| "completed".to_string());
    let side_effects =
        routine_actions::any_side_effects(records, &attempt.routine.id, &attempt.firing);
    let recovery = routine_recovery::recovery_owed(records, &attempt.routine.id);
    append_finished(
        store,
        records,
        attempt,
        run_id.as_ref(),
        &run_state,
        "succeeded",
        side_effects,
        false,
    )?;
    if let Some(failures) = recovery {
        routine_recovery::record_recovery(state, store, records, attempt, failures)?;
    }
    Ok(report_event(
        "routine",
        &attempt.routine.id,
        "succeeded",
        run_id.as_deref(),
    ))
}

pub(super) fn finish_skipped(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
) -> Result<Flow, String> {
    let run_id = routine_actions::last_agent_run(records, &attempt.routine.id, &attempt.firing);
    let run_state = run_id
        .as_deref()
        .and_then(|id| store.run(id).ok().flatten())
        .map(|detail| detail.run.state.to_string())
        .unwrap_or_else(|| "completed".to_string());
    let side_effects =
        routine_actions::any_side_effects(records, &attempt.routine.id, &attempt.firing);
    append_finished(
        store,
        records,
        attempt,
        run_id.as_ref(),
        &run_state,
        "skipped",
        side_effects,
        false,
    )?;
    Ok(Flow::Stop(Some(report_event(
        "routine",
        &attempt.routine.id,
        "skipped",
        Some("condition_not_met"),
    ))))
}

#[allow(clippy::too_many_arguments)]
fn append_finished(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    run_id: Option<&String>,
    run_state: &str,
    completion: &str,
    side_effects_possible: bool,
    retry_scheduled: bool,
) -> Result<(), String> {
    let mut entries = attempt.base("finished");
    entries.push(("run_id", Json::from(run_id.cloned())));
    entries.push(("run_state", Json::string(run_state)));
    entries.push(("completion_status", Json::string(completion)));
    entries.push(("side_effects_possible", Json::from(side_effects_possible)));
    entries.push(("retry_scheduled", Json::from(retry_scheduled)));
    entries.push(("finished_at", Json::string(attempt.now)));
    routine_runner::append(
        store,
        records,
        records::ROUTINE_FINISHED,
        Json::object(entries),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn fail_attempt(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    run_state: &str,
    completion: &'static str,
    retryable: bool,
    side_effects_possible: bool,
) -> Result<Flow, String> {
    let completion = if side_effects_possible && completion == "failed" {
        "unknown"
    } else {
        completion
    };
    let current = schedule_parse::fingerprint(&attempt.routine.schedule);
    let retry = retryable
        && !side_effects_possible
        && attempt.routine.enabled
        && attempt.attempt < attempt.routine.retry.max_attempts
        && attempt.fingerprint == current;
    let run_id = routine_actions::last_agent_run(records, &attempt.routine.id, &attempt.firing);
    append_finished(
        store,
        records,
        attempt,
        run_id.as_ref(),
        run_state,
        completion,
        side_effects_possible,
        retry,
    )?;
    if retry {
        let open = OpenFiring {
            firing: attempt.firing.clone(),
            firing_id: attempt.firing_id.clone(),
            attempt: attempt.attempt,
            scheduled_for: attempt.scheduled_for.clone(),
            fingerprint: attempt.fingerprint.clone(),
            run_id,
            at: attempt.now.to_string(),
            manual: attempt.manual,
            trigger_kind: attempt.trigger_kind.clone(),
            trigger_event: attempt.trigger_event.clone(),
        };
        routine_settle::schedule_retry(store, records, attempt.routine, &open, attempt.now)?;
    } else {
        routine_notify::maybe_alert(state, store, records, attempt)?;
    }
    Ok(Flow::Stop(Some(report_event(
        "routine",
        &attempt.routine.id,
        completion,
        Some(run_state),
    ))))
}
