use std::sync::Arc;

use crate::bots::config;
use crate::channel::ChannelState;
use crate::json::Json;
use crate::store::Store;
use crate::watchers;

use super::report;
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
    }
    Ok(events)
}
