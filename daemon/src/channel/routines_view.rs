//! What `/v1/routines` shows: each routine file, and each assistant's own
//! cron schedule read as a routine that the person edits on the assistant.

use std::sync::Arc;

use crate::bots::config::{BotConfig, Schedule};
use crate::json::Json;
use crate::routines::model::{FieldError, Routine, RoutineSchedule, RoutineTrigger};
use crate::routines::{store, timing};
use crate::scheduler::{format_utc, parse_utc};

use super::ChannelState;
use super::problem::Problem;

pub(super) const ASSISTANT_PREFIX: &str = "assistant:";
const UPCOMING: usize = 5;

fn now_epoch() -> i64 {
    parse_utc(&crate::time::now_rfc3339()).unwrap_or(0)
}

fn upcoming(routine: &Routine, count: usize) -> Json {
    match timing::upcoming(routine, now_epoch(), count) {
        Ok(times) => Json::Array(
            times
                .into_iter()
                .map(|at| Json::string(format_utc(at)))
                .collect(),
        ),
        Err(_) => Json::Array(Vec::new()),
    }
}

pub(super) fn routine_view(state: &Arc<ChannelState>, routine: &Routine) -> Json {
    let mut entries = match store::to_json(routine) {
        Json::Object(entries) => entries,
        _ => Vec::new(),
    };
    let records = state.store.scheduler_records();
    let last = crate::scheduler::routine_firings(&records, routine, 1)
        .into_iter()
        .next()
        .unwrap_or(Json::Null);
    let next = upcoming(routine, 1)
        .as_array()
        .and_then(|items| items.first().cloned());
    entries.push(("source".to_string(), Json::string("routine")));
    entries.push(("editable".to_string(), Json::from(true)));
    entries.push((
        "next_fire_at".to_string(),
        if routine.enabled {
            next.unwrap_or(Json::Null)
        } else {
            Json::Null
        },
    ));
    entries.push(("last_firing".to_string(), last));
    Json::Object(entries)
}

/// An assistant's cron schedule as a read-only routine. It fires from
/// `scheduler/runner.rs` exactly as before; edits stay on the assistant.
pub(super) fn assistant_view(state: &Arc<ChannelState>, bot: &BotConfig) -> Option<Json> {
    let Schedule::Cron {
        expression,
        timezone,
    } = &bot.schedule
    else {
        return None;
    };
    let paused = crate::bots::pause::read(&state.app_data, &bot.id)
        .map(|pause| pause.paused)
        .unwrap_or(true);
    let as_routine = assistant_routine(bot, expression, timezone, !paused);
    let records = state.store.scheduler_records();
    let last = crate::scheduler::assistant_firings(&records, &bot.id, 1)
        .into_iter()
        .next()
        .unwrap_or(Json::Null);
    Some(Json::object(vec![
        ("id", Json::string(&as_routine.id)),
        ("name", Json::string(&bot.name)),
        ("agent", Json::string(&bot.id)),
        ("enabled", Json::from(!paused)),
        (
            "schedule",
            crate::routines::schedule_parse::to_json(&as_routine.schedule),
        ),
        (
            "steps",
            Json::Array(vec![Json::object(vec![
                ("kind", Json::string("agent_turn")),
                ("instruction", Json::string(&bot.job_description)),
            ])]),
        ),
        ("overlap", Json::string("queue_one")),
        ("source", Json::string("assistant_schedule")),
        ("editable", Json::from(false)),
        (
            "next_fire_at",
            upcoming(&as_routine, 1)
                .as_array()
                .and_then(|items| items.first().cloned())
                .unwrap_or(Json::Null),
        ),
        ("last_firing", last),
    ]))
}

fn assistant_routine(bot: &BotConfig, expression: &str, timezone: &str, enabled: bool) -> Routine {
    use crate::routines::model::{
        Delivery, FailureAlert, Missed, MissedPolicy, Overlap, RetryPolicy, Step,
    };
    Routine {
        id: format!("{ASSISTANT_PREFIX}{}", bot.id),
        name: bot.name.clone(),
        agent: bot.id.clone(),
        enabled,
        schedule: RoutineSchedule::Cron {
            expression: expression.to_string(),
            timezone: timezone.to_string(),
        },
        triggers: Vec::new(),
        stagger_seconds: 0,
        steps: vec![Step::AgentTurn {
            instruction: bot.job_description.clone(),
        }],
        delivery: Delivery::default(),
        failure_alert: FailureAlert::default(),
        retry: RetryPolicy {
            max_attempts: 1,
            backoff_seconds: vec![30],
        },
        overlap: Overlap::QueueOne,
        missed: Missed {
            policy: MissedPolicy::RunLatest,
            late_limit_seconds: 0,
        },
        created_at: String::new(),
        updated_at: String::new(),
    }
}

pub(super) fn preview(routine: &Routine) -> Json {
    Json::object(vec![
        ("valid", Json::from(true)),
        ("next", upcoming(routine, UPCOMING)),
        (
            "stagger_offset_seconds",
            Json::from(timing::stagger_offset(routine)),
        ),
    ])
}

pub(super) fn field_problem(error: &FieldError) -> super::problem::Problem {
    super::problem::Problem::new(error.code, error.message.clone())
        .with_details(Json::object(vec![("field", Json::string(&error.field))]))
}
pub(super) fn check_watcher_sources(
    state: &Arc<ChannelState>,
    routine: &Routine,
) -> Result<(), (u16, Problem)> {
    for (index, trigger) in routine.triggers.iter().enumerate() {
        let RoutineTrigger::Watcher { source_id } = trigger else {
            continue;
        };
        match crate::watchers::source_exists(&state.app_data, source_id) {
            Ok(true) => {}
            Ok(false) => {
                return Err((
                    422,
                    field_problem(&FieldError::new(
                        "unknown_watcher",
                        &format!("triggers[{index}].source_id"),
                        format!("no watcher source {source_id}"),
                    )),
                ));
            }
            Err(error) => return Err((502, Problem::new("watcher_config_unavailable", error))),
        }
    }
    Ok(())
}
