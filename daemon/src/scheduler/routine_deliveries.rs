//! Reads over `routine delivery` records: notifications and failure alerts
//! that were delivered to the routine conversation or recorded for the Feed.

use crate::json::Json;

use super::records::{self, raw, scheduler_records, text};

fn deliveries(records: &[Json]) -> impl Iterator<Item = &Json> {
    scheduler_records(records)
        .into_iter()
        .filter(|record| {
            record.get("reason").and_then(Json::as_str) == Some(records::ROUTINE_DELIVERY)
        })
        .filter_map(raw)
}

/// Newest first, at most `limit`, optionally for one target, kind or routine.
pub(crate) fn list(
    records: &[Json],
    target: Option<&str>,
    kind: Option<&str>,
    routine_id: Option<&str>,
    limit: usize,
) -> Vec<Json> {
    let mut items: Vec<Json> = deliveries(records)
        .filter(|raw| target.is_none_or(|wanted| text(raw, "target") == Some(wanted)))
        .filter(|raw| kind.is_none_or(|wanted| text(raw, "kind") == Some(wanted)))
        .filter(|raw| routine_id.is_none_or(|wanted| text(raw, "routine_id") == Some(wanted)))
        .cloned()
        .collect();
    items.reverse();
    items.truncate(limit);
    items
}
