//! The scheduler records a due schedule leaves: skipped, fired with its run,
//! queued with its turn, or failed.

use crate::json::Json;
use crate::store::Store;

use super::records::{self, SCHEDULER_SESSION, SCHEDULER_SOURCE};
use super::report::event_with_seq as report_event_with_seq;
use super::run_bridge;
use super::runner::ScheduleContext;

pub(super) fn record_schedule_skip(
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
    reason: &str,
    existing_run_id: Json,
    existing_run_state: Json,
) -> Result<Option<Json>, String> {
    let mut entries = context.base("skipped");
    entries.push(("reason", Json::string(reason)));
    entries.push(("existing_run_id", existing_run_id));
    entries.push(("existing_run_state", existing_run_state));
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::SCHEDULE_SKIPPED,
        Json::object(entries),
    )?;
    let seq = records::store_seq(&stored);
    records.push(stored);
    Ok(Some(report_event_with_seq(
        "schedule",
        &context.bot.id,
        "skipped",
        Some(reason),
        seq,
    )))
}

pub(super) fn record_schedule_fired(
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
    run_id: String,
) -> Result<Option<Json>, String> {
    let extra = vec![("run_id", Json::string(&run_id))];
    record_schedule_started(
        store,
        records,
        context,
        ("fired", records::SCHEDULE_FIRED),
        extra,
        &run_id,
    )
}

pub(super) fn record_schedule_queued(
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
    conversation_id: &str,
    turn_id: &str,
) -> Result<Option<Json>, String> {
    let extra = run_bridge::queued_entries(conversation_id, turn_id);
    record_schedule_started(
        store,
        records,
        context,
        ("queued", records::SCHEDULE_QUEUED),
        extra,
        turn_id,
    )
}

/// A firing that ran (`fired`, with its run) or waits for the agent
/// (`queued`, with its turn).
fn record_schedule_started(
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
    (status, reason): (&str, &str),
    extra: Vec<(&'static str, Json)>,
    detail: &str,
) -> Result<Option<Json>, String> {
    let mut entries = context.base(status);
    entries.extend(extra);
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        reason,
        Json::object(entries),
    )?;
    let seq = records::store_seq(&stored);
    records.push(stored);
    Ok(Some(report_event_with_seq(
        "schedule",
        &context.bot.id,
        status,
        Some(detail),
        seq,
    )))
}

pub(super) fn record_schedule_error(
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
    code: &'static str,
    message: String,
) -> Result<Option<Json>, String> {
    let mut entries = context.base("failed");
    entries.push(("reason", Json::string(code)));
    entries.push(("detail", Json::string(&message)));
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::SCHEDULE_FAILED,
        Json::object(entries),
    )?;
    let seq = records::store_seq(&stored);
    records.push(stored);
    Ok(Some(report_event_with_seq(
        "schedule",
        &context.bot.id,
        "failed",
        Some(&message),
        seq,
    )))
}
