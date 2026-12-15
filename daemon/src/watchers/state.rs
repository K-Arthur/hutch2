use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::Json;
use crate::store::Store;

use super::scan::{self, Snapshot};

pub const WATCHER_SOURCE: &str = "hutch:watcher";
pub const WATCHER_SESSION: &str = "watcher";
pub const WATCH_ARMED: &str = "watch armed";
pub const WATCH_CHECKED: &str = "watch checked";
pub const WATCH_DIFF: &str = "watch diff";
pub const WATCH_ERROR: &str = "watch error";
pub const WATCH_WAKE_FAILED: &str = "watch wake failed";

static DIFF_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct SourceCursor {
    pub config_fingerprint: String,
    pub observed_at: String,
    pub observed_epoch: i64,
    pub snapshot: Option<Snapshot>,
}

pub type Cursors = BTreeMap<String, SourceCursor>;

pub fn append(store: &Store, reason: &str, raw: Json) -> Result<Json, String> {
    store
        .append_session_unmapped(WATCHER_SESSION, WATCHER_SOURCE, reason, raw)
        .map_err(|error| error.to_string())
}

pub fn next_diff_id(source_id: &str, now: &str) -> String {
    let counter = DIFF_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!(
        "watch-diff:{source_id}:{now}:{}-{counter}",
        crate::time::unix_millis()
    )
}

pub fn load_cursors(
    records: &[Json],
    parse: impl Fn(&str) -> Result<i64, String>,
) -> Result<Cursors, String> {
    let mut cursors = Cursors::new();
    for record in records {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some(WATCHER_SOURCE)
        {
            continue;
        }
        let Some(raw) = record.get("raw") else {
            continue;
        };
        let Some(source_id) = raw.get("source_id").and_then(Json::as_str) else {
            continue;
        };
        let Some(fingerprint) = raw.get("source_fingerprint").and_then(Json::as_str) else {
            continue;
        };
        let Some(observed_at) = raw.get("observed_at").and_then(Json::as_str) else {
            continue;
        };
        let observed_epoch = parse(observed_at)?;
        let reason = record.get("reason").and_then(Json::as_str).unwrap_or("");
        apply_record(
            &mut cursors,
            reason,
            raw,
            source_id,
            fingerprint,
            observed_at,
            observed_epoch,
        )?;
    }
    Ok(cursors)
}

fn apply_record(
    cursors: &mut Cursors,
    reason: &str,
    raw: &Json,
    source_id: &str,
    fingerprint: &str,
    observed_at: &str,
    observed_epoch: i64,
) -> Result<(), String> {
    if reason == WATCH_ARMED || reason == WATCH_DIFF {
        let snapshot = raw
            .get("snapshot")
            .ok_or_else(|| format!("{reason} record for {source_id} has no snapshot"))?;
        let snapshot = scan::snapshot_from_json(snapshot)?;
        cursors.insert(
            source_id.to_string(),
            SourceCursor {
                config_fingerprint: fingerprint.to_string(),
                observed_at: observed_at.to_string(),
                observed_epoch,
                snapshot: Some(snapshot),
            },
        );
        return Ok(());
    }
    if reason == WATCH_CHECKED || reason == WATCH_ERROR {
        let entry = cursors
            .entry(source_id.to_string())
            .or_insert_with(|| SourceCursor {
                config_fingerprint: fingerprint.to_string(),
                observed_at: observed_at.to_string(),
                observed_epoch,
                snapshot: None,
            });
        if entry.config_fingerprint == fingerprint {
            entry.observed_at = observed_at.to_string();
            entry.observed_epoch = observed_epoch;
        }
    }
    Ok(())
}

pub fn record_wake_failed(
    store: &Store,
    source_id: &str,
    diff_id: &str,
    bot_id: &str,
    detail: &str,
    now: &str,
) -> Result<Json, String> {
    let raw = Json::object(vec![
        ("source_id", Json::string(source_id)),
        ("diff_id", Json::string(diff_id)),
        ("bot_id", Json::string(bot_id)),
        ("detail", Json::string(detail)),
        ("observed_at", Json::string(now)),
        ("status", Json::string("wake_failed")),
    ]);
    append(store, WATCH_WAKE_FAILED, raw)
}
