//! The record of each inbound webhook call, and the reads the webhook
//! panel and the duplicate check need.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;

use super::clock::parse_utc;
use super::records::{self, SCHEDULER_SESSION, SCHEDULER_SOURCE, raw, scheduler_records, text};

pub(crate) fn record(state: &Arc<ChannelState>, entry: Json) -> Result<(), String> {
    records::append(
        state.ingest.store(),
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::WEBHOOK_DELIVERY,
        entry,
    )
    .map(|_| ())
}

fn deliveries(records: &[Json]) -> impl Iterator<Item = &Json> {
    scheduler_records(records)
        .into_iter()
        .filter(|record| {
            record.get("reason").and_then(Json::as_str) == Some(records::WEBHOOK_DELIVERY)
        })
        .filter_map(raw)
}

/// The accepted delivery an `Idempotency-Key` already started on `path`
/// within `window` seconds of `now`, if any.
pub(crate) fn duplicate_of(
    records: &[Json],
    path: &str,
    key_sha256: &str,
    now: i64,
    window: i64,
) -> Option<Json> {
    deliveries(records)
        .filter(|raw| text(raw, "path") == Some(path))
        .filter(|raw| text(raw, "idempotency_key_sha256") == Some(key_sha256))
        .filter(|raw| text(raw, "status") == Some("accepted"))
        .filter(|raw| {
            text(raw, "received_at")
                .and_then(|at| parse_utc(at).ok())
                .is_some_and(|at| now - at <= window)
        })
        .last()
        .cloned()
}

/// Newest first, at most `limit`, optionally for one path.
pub(crate) fn list(records: &[Json], path: Option<&str>, limit: usize) -> Vec<Json> {
    let mut items: Vec<Json> = deliveries(records)
        .filter(|raw| path.is_none_or(|wanted| text(raw, "path") == Some(wanted)))
        .cloned()
        .collect();
    items.reverse();
    items.truncate(limit);
    items
}
