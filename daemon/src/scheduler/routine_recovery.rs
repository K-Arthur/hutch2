//! "Working again" after an alerted failure streak ends in a success
//! (Figma AI07). Delivered once per alert, scrubbed fail-closed like every
//! other routine notification.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;
use crate::store::Store;

use super::records::{self, raw, text};
use super::routine_notify::{append_delivery, clean_text, deliver_conversation};
use super::routine_records;
use super::routine_runner::Attempt;

/// The failure streak when an alert is still waiting for a later success to
/// say it is working again.
pub(super) fn recovery_owed(records: &[Json], routine_id: &str) -> Option<u32> {
    let mut streak = 0u32;
    let mut alerted = false;
    for record in routine_records::of_routine(records, routine_id) {
        let reason = record.get("reason").and_then(Json::as_str).unwrap_or("");
        let Some(raw) = raw(record) else { continue };
        match reason {
            records::ROUTINE_FINISHED => {
                let completion = text(raw, "completion_status").unwrap_or("");
                let retrying = raw.get("retry_scheduled").and_then(Json::as_bool) == Some(true);
                match completion {
                    "succeeded" | "skipped" => {
                        streak = 0;
                        alerted = false;
                    }
                    "failed" | "unknown" if !retrying => streak = streak.saturating_add(1),
                    _ => {}
                }
            }
            records::ROUTINE_INTERRUPTED => streak = streak.saturating_add(1),
            records::ROUTINE_FAILED => {
                let retrying = raw.get("retry_scheduled").and_then(Json::as_bool) == Some(true);
                if !retrying {
                    streak = streak.saturating_add(1);
                }
            }
            records::ROUTINE_ALERT => alerted = true,
            _ => {}
        }
    }
    (alerted && streak > 0).then_some(streak)
}

pub(super) fn record_recovery(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    failures: u32,
) -> Result<(), String> {
    let routine = attempt.routine;
    let now = attempt.now;
    let failed = if failures == 1 {
        "1 failed run".to_string()
    } else {
        format!("{failures} failed runs")
    };
    let text = clean_text(
        state,
        &format!(
            "Routine \"{}\" is working again after {failed}.",
            routine.name
        ),
    );
    deliver_recovery(state, store, records, attempt, &text, now)
}

fn deliver_recovery(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    text: &str,
    now: &str,
) -> Result<(), String> {
    let routine = attempt.routine;
    let firing_meta = [
        ("firing", Json::string(&attempt.firing)),
        ("firing_id", Json::string(&attempt.firing_id)),
        ("attempt", Json::from(attempt.attempt)),
    ];
    if routine.delivery.conversation {
        let (status, extra) = deliver_conversation(state, routine, text);
        let mut entries = vec![
            ("routine_id", Json::string(&routine.id)),
            ("bot_id", Json::string(&routine.agent)),
            ("kind", Json::string("notify")),
            ("target", Json::string("conversation")),
            ("status", Json::string(status)),
            ("delivered_at", Json::string(now)),
        ];
        entries.extend(firing_meta.iter().cloned());
        entries.extend(extra);
        append_delivery(store, records, entries)?;
    }
    if routine.delivery.feed {
        let mut entries = vec![
            ("routine_id", Json::string(&routine.id)),
            ("bot_id", Json::string(&routine.agent)),
            ("kind", Json::string("notify")),
            ("target", Json::string("feed")),
            ("status", Json::string("delivered")),
            ("title", Json::string(&routine.name)),
            ("text", Json::string(text)),
            ("delivered_at", Json::string(now)),
        ];
        entries.extend(firing_meta);
        append_delivery(store, records, entries)?;
    }
    Ok(())
}
