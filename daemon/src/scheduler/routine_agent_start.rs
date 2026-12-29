//! Starting an agent-turn step: hold checks, prompt with the untrusted event,
//! starting or queueing the routine conversation turn, and recorded outcomes.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;
use crate::routines::model::Step;
use crate::store::Store;

use super::pause_gate;
use super::records;
use super::report::event as report_event;
use super::routine_notify;
use super::routine_runner::{self, Attempt};
use super::routine_settle;
use super::routine_steps::{Flow, fail_attempt, write_step};
use super::run_bridge::{self, BotStart};

fn mid_run_hold(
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
    Ok(None)
}

pub(super) fn start_agent(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
) -> Result<Flow, String> {
    let hold = if index == 0 {
        routine_runner::hold_reason(state, attempt)?
    } else {
        mid_run_hold(state, attempt)?
    };
    if let Some((reason, detail)) = hold {
        return hold_agent(state, store, records, attempt, index, reason, detail);
    }
    let Step::AgentTurn { instruction } = &attempt.routine.steps[index] else {
        return Err("agent_step called for a non-agent step".to_string());
    };
    let prompt = agent_prompt(attempt, index, instruction);
    let origin_ref = if index == 0 {
        format!("routine:{}", attempt.routine.id)
    } else {
        format!("routine:{}:step:{}", attempt.routine.id, index)
    };
    let mut run_raw = attempt.base("started");
    run_raw.push(("step_index", Json::from(index as u32)));
    run_raw.push(("step_kind", Json::string("agent_turn")));
    let started = run_bridge::start_bot_run(
        state,
        &attempt.routine.agent,
        &prompt,
        origin_ref,
        records::ROUTINE_RUN,
        Json::object(run_raw),
    );
    match started {
        Ok(BotStart::Started(run_id)) => started_agent(store, records, attempt, index, run_id),
        Ok(BotStart::Queued {
            conversation_id,
            turn_id,
        }) => queued_agent(store, records, attempt, index, conversation_id, turn_id),
        Err((status, code, message)) => failed_start(
            state, store, records, attempt, index, status, code, &message,
        ),
    }
}

fn hold_agent(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    reason: &str,
    detail: String,
) -> Result<Flow, String> {
    if index == 0 {
        let event = routine_runner::skip(store, records, attempt, reason, &detail)?;
        return Ok(Flow::Stop(Some(event)));
    }
    write_step(
        store,
        records,
        attempt,
        index,
        "failed",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("finished_at", Json::string(attempt.now)),
            ("code", Json::string(reason)),
            ("detail", Json::string(detail)),
        ],
    )?;
    fail_attempt(
        state,
        store,
        records,
        attempt,
        "not_started",
        "failed",
        false,
        false,
    )
}

fn started_agent(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    run_id: String,
) -> Result<Flow, String> {
    write_step(
        store,
        records,
        attempt,
        index,
        "running",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("run_id", Json::string(&run_id)),
        ],
    )?;
    let mut entries = attempt.base("fired");
    entries.push(("run_id", Json::string(&run_id)));
    entries.push(("step_index", Json::from(index as u32)));
    entries.push(("step_kind", Json::string("agent_turn")));
    routine_runner::append(
        store,
        records,
        records::ROUTINE_FIRED,
        Json::object(entries),
    )?;
    Ok(Flow::Stop(Some(report_event(
        "routine",
        &attempt.routine.id,
        "fired",
        Some(&run_id),
    ))))
}

fn queued_agent(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    conversation_id: String,
    turn_id: String,
) -> Result<Flow, String> {
    write_step(
        store,
        records,
        attempt,
        index,
        "running",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("conversation_id", Json::string(&conversation_id)),
            ("turn_id", Json::string(&turn_id)),
        ],
    )?;
    let mut entries = attempt.base("queued");
    entries.extend(run_bridge::queued_entries(&conversation_id, &turn_id));
    entries.push(("step_index", Json::from(index as u32)));
    entries.push(("step_kind", Json::string("agent_turn")));
    routine_runner::append(
        store,
        records,
        records::ROUTINE_QUEUED,
        Json::object(entries),
    )?;
    Ok(Flow::Stop(Some(report_event(
        "routine",
        &attempt.routine.id,
        "queued",
        Some(&turn_id),
    ))))
}

#[allow(clippy::too_many_arguments)]
fn failed_start(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    status: u16,
    code: &str,
    message: &str,
) -> Result<Flow, String> {
    write_step(
        store,
        records,
        attempt,
        index,
        "failed",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("finished_at", Json::string(attempt.now)),
            ("code", Json::string(code)),
        ],
    )?;
    let event = routine_settle::start_failed(store, records, attempt, status, code, message)?;
    let retry = status >= 500
        && attempt.routine.enabled
        && attempt.attempt < attempt.routine.retry.max_attempts;
    if !retry {
        routine_notify::maybe_alert(state, store, records, attempt)?;
    }
    Ok(Flow::Stop(Some(event)))
}

fn agent_prompt(attempt: &Attempt<'_>, index: usize, instruction: &str) -> String {
    let first_agent = attempt.routine.steps[..index]
        .iter()
        .all(|step| !matches!(step, Step::AgentTurn { .. }));
    match (&attempt.trigger_event, first_agent) {
        (Some(event), true) => {
            let source = event.get("kind").and_then(Json::as_str).unwrap_or("event");
            format!(
                "{instruction}\n\nTriggered event:\n{}",
                crate::hooks::untrusted_event(source, &event.to_string())
            )
        }
        _ => instruction.to_string(),
    }
}
