//! Wait, typed page-change condition and notify steps.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;
use crate::store::Store;

use super::clock::{format_utc, parse_utc};
use super::records;
use super::routine_notify;
use super::routine_records;
use super::routine_runner::Attempt;
use super::routine_steps::{Flow, fail_attempt, finish_skipped, previous_step_field, write_step};

pub(super) fn wait_step(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    seconds: u32,
    now_epoch: i64,
) -> Result<Flow, String> {
    let latest =
        routine_records::latest_step(records, &attempt.routine.id, &attempt.firing, index as u32)
            .cloned();
    if previous_step_field(&latest, "status").as_deref() == Some("waiting") {
        let available =
            previous_step_field(&latest, "available_at").and_then(|at| parse_utc(&at).ok());
        if available.is_some_and(|at| now_epoch >= at) {
            let started = previous_step_field(&latest, "started_at")
                .unwrap_or_else(|| attempt.now.to_string());
            write_step(
                store,
                records,
                attempt,
                index,
                "done",
                vec![
                    ("started_at", Json::string(&started)),
                    ("finished_at", Json::string(attempt.now)),
                    ("side_effects_possible", Json::from(false)),
                ],
            )?;
            return Ok(Flow::Continue);
        }
        return Ok(Flow::Stop(None));
    }
    let available_at = format_utc(now_epoch + i64::from(seconds));
    write_step(
        store,
        records,
        attempt,
        index,
        "waiting",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("available_at", Json::string(&available_at)),
        ],
    )?;
    Ok(Flow::Stop(None))
}

pub(super) fn condition_step(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    url: &str,
) -> Result<Flow, String> {
    match routine_notify::fetch_page_digest(url) {
        Err(error) => condition_failed(state, store, records, attempt, index, url, &error),
        Ok(digest) => condition_observed(state, store, records, attempt, index, url, digest),
    }
}

fn condition_failed(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    url: &str,
    error: &str,
) -> Result<Flow, String> {
    let detail = state.scrubber.scrub_text(error);
    write_step(
        store,
        records,
        attempt,
        index,
        "failed",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("finished_at", Json::string(attempt.now)),
            ("code", Json::string("page_unavailable")),
            ("detail", Json::string(detail)),
            ("url", Json::string(url)),
        ],
    )?;
    let prior = routine_records::prior_side_effects(
        records,
        &attempt.routine.id,
        &attempt.firing,
        index as u32,
    );
    fail_attempt(
        state, store, records, attempt, "failed", "failed", true, prior,
    )
}

fn condition_observed(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    url: &str,
    digest: String,
) -> Result<Flow, String> {
    let previous = routine_records::last_page_digest(records, &attempt.routine.id, url);
    let changed = previous.as_deref() != Some(digest.as_str());
    let outcome = if changed {
        "condition_true"
    } else {
        "condition_false"
    };
    write_step(
        store,
        records,
        attempt,
        index,
        "done",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("finished_at", Json::string(attempt.now)),
            ("check", Json::string("page_changed")),
            ("url", Json::string(url)),
            ("body_sha256", Json::string(&digest)),
            ("changed", Json::from(changed)),
            ("outcome", Json::string(outcome)),
            ("side_effects_possible", Json::from(false)),
        ],
    )?;
    if changed {
        return Ok(Flow::Continue);
    }
    for later in (index + 1)..attempt.routine.steps.len() {
        write_step(
            store,
            records,
            attempt,
            later,
            "skipped",
            vec![
                ("started_at", Json::string(attempt.now)),
                ("finished_at", Json::string(attempt.now)),
                ("reason", Json::string("condition_not_met")),
            ],
        )?;
    }
    let _ = state;
    finish_skipped(store, records, attempt)
}

pub(super) fn notify_step(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    text: Option<&str>,
) -> Result<Flow, String> {
    let text = match text {
        Some(text) => text.to_string(),
        None => match routine_notify::last_answer(
            store,
            records,
            &attempt.routine.id,
            &attempt.firing,
            index as u32,
        ) {
            Some(answer) => answer,
            None => return notify_no_answer(state, store, records, attempt, index),
        },
    };
    let delivered = routine_notify::deliver(
        state,
        store,
        records,
        attempt.routine,
        attempt,
        index as u32,
        "notify",
        &text,
        attempt.now,
    );
    match delivered {
        Ok(outcome) if !outcome.failed => {
            notify_sent(store, records, attempt, index, outcome.delivered)
        }
        Ok(outcome) => notify_failed(state, store, records, attempt, index, outcome.delivered),
        Err(error) => notify_error(state, store, records, attempt, index, &error),
    }
}

fn notify_sent(
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    delivered: bool,
) -> Result<Flow, String> {
    write_step(
        store,
        records,
        attempt,
        index,
        "done",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("finished_at", Json::string(attempt.now)),
            (
                "outcome",
                Json::string(if delivered { "sent" } else { "not_sent" }),
            ),
            ("side_effects_possible", Json::from(delivered)),
        ],
    )?;
    Ok(Flow::Continue)
}

fn notify_error(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    error: &str,
) -> Result<Flow, String> {
    let detail = state.scrubber.scrub_text(error);
    write_step(
        store,
        records,
        attempt,
        index,
        "failed",
        vec![
            ("started_at", Json::string(attempt.now)),
            ("finished_at", Json::string(attempt.now)),
            ("code", Json::string("delivery_failed")),
            ("detail", Json::string(detail)),
        ],
    )?;
    notify_failed(state, store, records, attempt, index, false)
}

fn notify_no_answer(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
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
            ("code", Json::string("no_answer")),
        ],
    )?;
    let prior = routine_records::prior_side_effects(
        records,
        &attempt.routine.id,
        &attempt.firing,
        index as u32,
    );
    fail_attempt(
        state, store, records, attempt, "failed", "failed", true, prior,
    )
}

fn notify_failed(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    index: usize,
    delivered: bool,
) -> Result<Flow, String> {
    if delivered {
        write_step(
            store,
            records,
            attempt,
            index,
            "failed",
            vec![
                ("started_at", Json::string(attempt.now)),
                ("finished_at", Json::string(attempt.now)),
                ("code", Json::string("delivery_failed")),
                ("side_effects_possible", Json::from(true)),
            ],
        )?;
    }
    fail_attempt(
        state, store, records, attempt, "failed", "unknown", false, true,
    )
}

pub(super) fn last_agent_run(records: &[Json], routine_id: &str, firing: &str) -> Option<String> {
    let mut found = None;
    for record in routine_records::of_routine(records, routine_id) {
        if record.get("reason").and_then(Json::as_str) != Some(records::ROUTINE_STEP) {
            continue;
        }
        let Some(raw) = records::raw(record) else {
            continue;
        };
        if records::text(raw, "firing") != Some(firing)
            || records::text(raw, "step_kind") != Some("agent_turn")
            || records::text(raw, "status") != Some("done")
        {
            continue;
        }
        if let Some(run_id) = records::text(raw, "run_id") {
            found = Some(run_id.to_string());
        }
    }
    found
}

pub(super) fn any_side_effects(records: &[Json], routine_id: &str, firing: &str) -> bool {
    routine_records::of_routine(records, routine_id)
        .into_iter()
        .any(|record| {
            if record.get("reason").and_then(Json::as_str) != Some(records::ROUTINE_STEP) {
                return false;
            }
            let Some(raw) = records::raw(record) else {
                return false;
            };
            records::text(raw, "firing") == Some(firing)
                && records::text(raw, "status") == Some("done")
                && raw.get("side_effects_possible").and_then(Json::as_bool) == Some(true)
        })
}
