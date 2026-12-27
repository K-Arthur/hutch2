use std::sync::Arc;

use crate::channel::{ChannelState, RunRecordSpec, StartRequest, start_run};
use crate::json::Json;
use crate::store::{RunView, Store};

use super::records::SCHEDULER_SOURCE;

pub(super) type StartError = (u16, &'static str, String);

pub(super) fn busy_run(store: &Store, bot_id: &str) -> Result<Option<RunView>, String> {
    let runs = store.runs().map_err(|error| error.to_string())?;
    Ok(runs
        .into_iter()
        .find(|run| run.bot_id == bot_id && !run.terminal))
}

pub(super) fn start_bot_run(
    state: &Arc<ChannelState>,
    bot_id: &str,
    prompt: &str,
    origin_ref: String,
    record_reason: &'static str,
    record_raw: Json,
) -> Result<String, StartError> {
    start_run(
        state,
        StartRequest {
            prompt,
            bot_id,
            origin_channel: None,
            origin_ref: Some(origin_ref),
            channel_record: None,
            run_record: Some(RunRecordSpec {
                source: SCHEDULER_SOURCE,
                reason: record_reason,
                raw: record_raw,
            }),
            private: None,
            persistent: None,
            verification: None,
            conversation: None,
        },
    )
}
