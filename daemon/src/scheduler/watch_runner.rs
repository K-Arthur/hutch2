use std::sync::Arc;

use crate::bots::config;
use crate::channel::ChannelState;
use crate::json::Json;
use crate::store::Store;
use crate::watchers;

use super::report;
use super::routine_runner;
use super::trigger_dispatch;

pub(super) fn process(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    now: &str,
) -> Result<Vec<Json>, String> {
    let poll = watchers::poll(&state.app_data, store, records, now)?;
    let mut events = poll.events;
    for wake in &poll.wakes {
        match config::load_optional(&state.app_data, &wake.bot_id)? {
            Some(bot) => {
                let event =
                    trigger_dispatch::dispatch_watch(state, store, records, &bot, wake, now)?;
                events.push(event);
            }
            None => {
                let detail = format!(
                    "watcher {} wakes unknown bot {}",
                    wake.source_id, wake.bot_id
                );
                let stored = watchers::record_wake_failed(
                    store,
                    &wake.source_id,
                    &wake.diff_id,
                    &wake.bot_id,
                    &detail,
                    now,
                )?;
                let seq = stored.get("store_seq").and_then(Json::as_u64).unwrap_or(0);
                records.push(stored);
                events.push(report::event_with_seq(
                    "watcher",
                    &wake.source_id,
                    "wake_failed",
                    Some(&detail),
                    seq,
                ));
            }
        }
        dispatch_routine_wakes(state, store, records, wake, &mut events, now)?;
    }
    Ok(events)
}

fn dispatch_routine_wakes(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    wake: &crate::watchers::WatchWake,
    events: &mut Vec<Json>,
    now: &str,
) -> Result<(), String> {
    let event = watch_event(wake);
    for routine in crate::routines::store::list(&state.app_data)? {
        let listens = routine.triggers.iter().any(|trigger| {
            matches!(
                trigger,
                crate::routines::model::RoutineTrigger::Watcher { source_id }
                    if *source_id == wake.source_id
            )
        });
        if listens {
            events.push(routine_runner::trigger_fire(
                state,
                store,
                records,
                &routine,
                "watcher",
                event.clone(),
                now,
            )?);
        }
    }
    Ok(())
}

fn watch_event(wake: &crate::watchers::WatchWake) -> Json {
    Json::object(vec![
        ("kind", Json::string("watch")),
        ("watcher_id", Json::string(&wake.source_id)),
        ("source_kind", Json::string(&wake.source_kind)),
        ("diff_id", Json::string(&wake.diff_id)),
        ("changed_count", Json::from(wake.changes.len() as u64)),
        ("changes", Json::Array(wake.changes.clone())),
    ])
}
