use std::sync::Arc;

use crate::bots::config::BotConfig;
use crate::bots::triggers::EventTrigger;
use crate::channel::ChannelState;
use crate::hooks::tokens::HookTarget;
use crate::json::Json;
use crate::store::Store;

use super::routine_runner;
use super::trigger_dispatch::{PendingEvent, dispatch};

#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_bots(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    bots: &[BotConfig],
    wanted: &str,
    event: &Json,
    only: Option<&[HookTarget]>,
    now: &str,
) -> Result<Vec<Json>, String> {
    let mut results = Vec::new();
    for bot in bots {
        if only.is_some_and(|holders| {
            !holders.iter().any(|target| {
                target.kind == crate::hooks::tokens::TARGET_BOT && target.id == bot.id
            })
        }) {
            continue;
        }
        for (index, trigger) in bot.triggers.iter().enumerate() {
            if !webhook_matches(trigger, wanted) {
                continue;
            }
            results.push(dispatch(
                state,
                store,
                records,
                PendingEvent {
                    bot,
                    index,
                    trigger,
                    event,
                    observed: None,
                    now,
                },
            )?);
        }
    }
    Ok(results)
}

pub(super) fn dispatch_routines(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    wanted: &str,
    event: &Json,
    only: Option<&[HookTarget]>,
    now: &str,
) -> Result<Vec<Json>, String> {
    let mut results = Vec::new();
    let routines = crate::routines::store::list(&state.app_data)?;
    for routine in &routines {
        if only.is_some_and(|holders| {
            !holders.iter().any(|target| {
                target.kind == crate::hooks::tokens::TARGET_ROUTINE && target.id == routine.id
            })
        }) {
            continue;
        }
        if !routine.triggers.iter().any(|trigger| {
            matches!(trigger, crate::routines::model::RoutineTrigger::Webhook { path } if path == wanted)
        }) {
            continue;
        }
        results.push(routine_runner::trigger_fire(
            state,
            store,
            records,
            routine,
            "webhook",
            event.clone(),
            now,
        )?);
    }
    Ok(results)
}

pub(super) fn webhook_matches(trigger: &EventTrigger, wanted: &str) -> bool {
    match trigger {
        EventTrigger::Webhook { path } => crate::hooks::tokens::normalize(path) == wanted,
        _ => false,
    }
}
