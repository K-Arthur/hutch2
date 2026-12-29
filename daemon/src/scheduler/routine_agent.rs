//! Agent-turn steps: start and queue runs, follow approval waits, and settle
//! a finished run into step progress with never-blind-retry semantics.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;
use crate::store::Store;

use super::routine_agent_start;
use super::routine_records;
use super::routine_runner::Attempt;
use super::routine_settle;
use super::routine_steps::{Flow, fail_attempt, previous_step_field, write_step};

pub(super) fn agent_step(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
) -> Result<Flow, String> {
    let latest =
        routine_records::latest_step(records, &attempt.routine.id, &attempt.firing, index as u32)
            .cloned();
    let current = latest
        .as_ref()
        .and_then(|raw| raw.get("firing_id"))
        .and_then(Json::as_str)
        == Some(attempt.firing_id.as_str());
    let status = previous_step_field(&latest, "status").unwrap_or_default();
    if current && matches!(status.as_str(), "running" | "waiting_for_you") {
        return continue_agent(state, store, records, attempt, index, &latest);
    }
    routine_agent_start::start_agent(state, store, records, attempt, index)
}

fn continue_agent(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    latest: &Option<Json>,
) -> Result<Flow, String> {
    let started_at =
        previous_step_field(latest, "started_at").unwrap_or_else(|| attempt.now.to_string());
    let queued_at =
        previous_step_field(latest, "evaluated_at").unwrap_or_else(|| started_at.clone());
    let run_id = previous_step_field(latest, "run_id").or_else(|| {
        routine_records::step_run_id(
            records,
            &attempt.routine.id,
            &attempt.firing_id,
            index as u32,
        )
    });
    let Some(run_id) = run_id else {
        return queue_wait(
            state,
            store,
            records,
            attempt,
            index,
            &started_at,
            &queued_at,
        );
    };
    let Some(detail) = store.run(&run_id).map_err(|error| error.to_string())? else {
        return Ok(Flow::Stop(None));
    };
    if !detail.run.terminal {
        refresh_running(
            state,
            store,
            records,
            attempt,
            index,
            latest,
            &run_id,
            &started_at,
        )?;
        return Ok(Flow::Stop(None));
    }
    settle_agent_run(state, store, records, attempt, index, &run_id, &started_at)
}

fn queue_wait(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    started_at: &str,
    queued_at: &str,
) -> Result<Flow, String> {
    if !routine_settle::queue_expired(queued_at, attempt.now) {
        return Ok(Flow::Stop(None));
    }
    write_step(
        store,
        records,
        attempt,
        index,
        "failed",
        vec![
            ("started_at", Json::string(started_at)),
            ("finished_at", Json::string(attempt.now)),
            ("code", Json::string("queue_expired")),
        ],
    )?;
    fail_attempt(
        state,
        store,
        records,
        attempt,
        "not_started",
        "failed",
        true,
        false,
    )
}

fn settle_agent_run(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    run_id: &str,
    started_at: &str,
) -> Result<Flow, String> {
    let Some(ending) = routine_settle::run_ending(store, run_id)? else {
        return Ok(Flow::Stop(None));
    };
    if ending.completion == "succeeded" {
        write_step(
            store,
            records,
            attempt,
            index,
            "done",
            vec![
                ("started_at", Json::string(started_at)),
                ("finished_at", Json::string(attempt.now)),
                ("run_id", Json::string(run_id)),
                (
                    "side_effects_possible",
                    Json::from(ending.side_effects_possible),
                ),
            ],
        )?;
        return Ok(Flow::Continue);
    }
    write_step(
        store,
        records,
        attempt,
        index,
        "failed",
        vec![
            ("started_at", Json::string(started_at)),
            ("finished_at", Json::string(attempt.now)),
            ("run_id", Json::string(run_id)),
            ("code", Json::string(ending.completion)),
            (
                "side_effects_possible",
                Json::from(ending.side_effects_possible),
            ),
        ],
    )?;
    fail_attempt(
        state,
        store,
        records,
        attempt,
        &ending.run_state,
        ending.completion,
        ending.retryable,
        ending.side_effects_possible,
    )
}

#[allow(clippy::too_many_arguments)]
fn refresh_running(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    latest: &Option<Json>,
    run_id: &str,
    started_at: &str,
) -> Result<(), String> {
    let status = previous_step_field(latest, "status").unwrap_or_default();
    let approval = store
        .run(run_id)
        .ok()
        .flatten()
        .and_then(|detail| detail.run.pending_approval_id)
        .filter(|id| !id.is_empty());
    match approval {
        Some(approval_id) => {
            if status != "waiting_for_you"
                || previous_step_field(latest, "approval_id").as_deref() != Some(&approval_id)
            {
                write_step(
                    store,
                    records,
                    attempt,
                    index,
                    "waiting_for_you",
                    vec![
                        ("started_at", Json::string(started_at)),
                        ("run_id", Json::string(run_id)),
                        ("approval_id", Json::string(&approval_id)),
                    ],
                )?;
            }
        }
        None if status != "running" => {
            write_step(
                store,
                records,
                attempt,
                index,
                "running",
                vec![
                    ("started_at", Json::string(started_at)),
                    ("run_id", Json::string(run_id)),
                ],
            )?;
        }
        None => {}
    }
    let _ = state;
    Ok(())
}
