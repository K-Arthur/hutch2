//! Cheap local watchers. They scan local mail directories, calendar files and
//! watched folders using filesystem identifiers, hashes and counts only. No
//! watcher calls a model or starts a run; above-bar diffs are returned to the
//! scheduler so it can wake a bot through S1.12's trigger path.

mod config;
mod scan;
mod state;

use std::path::Path;

use crate::json::Json;
use crate::scheduler::parse_utc;
use crate::store::Store;

pub use config::{SourceKind, WatchSource, WatcherConfig};
pub use state::{
    WATCH_ARMED, WATCH_CHECKED, WATCH_DIFF, WATCH_ERROR, WATCH_WAKE_FAILED, WATCHER_SESSION,
    WATCHER_SOURCE, record_wake_failed,
};

use scan::Snapshot;
use state::SourceCursor;

pub struct WatchWake {
    pub source_id: String,
    pub source_kind: String,
    pub bot_id: String,
    pub source_fingerprint: String,
    pub diff_id: String,
    pub diff_record: u64,
    pub changes: Vec<Json>,
}

pub struct PollReport {
    pub events: Vec<Json>,
    pub wakes: Vec<WatchWake>,
}

/// Whether the watcher config names this source id.
pub fn source_exists(app_data: &Path, source_id: &str) -> Result<bool, String> {
    Ok(config::load(app_data)?
        .sources
        .iter()
        .any(|source| source.id == source_id))
}

pub fn poll(
    app_data: &Path,
    store: &Store,
    records: &mut Vec<Json>,
    now: &str,
) -> Result<PollReport, String> {
    let config = config::load(app_data)?;
    let now_epoch = parse_utc(now)?;
    let mut cursors = state::load_cursors(records, parse_utc)?;
    let mut report = PollReport {
        events: Vec::new(),
        wakes: Vec::new(),
    };
    for source in &config.sources {
        poll_source(
            store,
            records,
            &mut cursors,
            source,
            now,
            now_epoch,
            &mut report,
        )?;
    }
    Ok(report)
}

fn poll_source(
    store: &Store,
    records: &mut Vec<Json>,
    cursors: &mut state::Cursors,
    source: &WatchSource,
    now: &str,
    now_epoch: i64,
    report: &mut PollReport,
) -> Result<(), String> {
    let fingerprint = source.config_fingerprint();
    if !is_due(cursors, source, &fingerprint, now_epoch) {
        return Ok(());
    }
    let same_source = cursors
        .get(&source.id)
        .is_some_and(|cursor| cursor.config_fingerprint == fingerprint);
    let prior = cursors
        .get(&source.id)
        .filter(|_| same_source)
        .and_then(|cursor| cursor.snapshot.clone());
    match scan::scan(source) {
        Ok(snapshot) => record_scanned(
            store,
            records,
            cursors,
            source,
            &fingerprint,
            prior,
            snapshot,
            now,
            now_epoch,
            report,
        ),
        Err(detail) => record_error(
            store,
            records,
            cursors,
            source,
            &fingerprint,
            &detail,
            now,
            now_epoch,
            report,
        ),
    }
}

fn is_due(
    cursors: &state::Cursors,
    source: &WatchSource,
    fingerprint: &str,
    now_epoch: i64,
) -> bool {
    cursors.get(&source.id).is_none_or(|cursor| {
        cursor.config_fingerprint != fingerprint
            || now_epoch >= cursor.observed_epoch + source.poll_seconds as i64
    })
}

#[allow(clippy::too_many_arguments)]
fn record_scanned(
    store: &Store,
    records: &mut Vec<Json>,
    cursors: &mut state::Cursors,
    source: &WatchSource,
    fingerprint: &str,
    prior: Option<Snapshot>,
    snapshot: Snapshot,
    now: &str,
    now_epoch: i64,
    report: &mut PollReport,
) -> Result<(), String> {
    match prior {
        Some(prior) => record_compare(
            store,
            records,
            cursors,
            source,
            fingerprint,
            prior,
            snapshot,
            now,
            now_epoch,
            report,
        ),
        None => record_armed(
            store,
            records,
            cursors,
            source,
            fingerprint,
            snapshot,
            now,
            now_epoch,
            report,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn record_armed(
    store: &Store,
    records: &mut Vec<Json>,
    cursors: &mut state::Cursors,
    source: &WatchSource,
    fingerprint: &str,
    snapshot: Snapshot,
    now: &str,
    now_epoch: i64,
    report: &mut PollReport,
) -> Result<(), String> {
    let raw = Json::object(vec![
        ("source_id", Json::string(&source.id)),
        ("watcher_kind", Json::string(source.kind.as_str())),
        ("source_fingerprint", Json::string(fingerprint)),
        ("observed_at", Json::string(now)),
        ("item_count", Json::from(snapshot.len())),
        ("snapshot", scan::snapshot_json(&snapshot)),
        ("status", Json::string("armed")),
    ]);
    let stored = state::append(store, state::WATCH_ARMED, raw)?;
    let seq = store_seq(&stored);
    records.push(stored);
    update_cursor(
        cursors,
        &source.id,
        fingerprint,
        now,
        now_epoch,
        Some(snapshot),
    );
    report.events.push(event(&source.id, "armed", None, seq));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn record_compare(
    store: &Store,
    records: &mut Vec<Json>,
    cursors: &mut state::Cursors,
    source: &WatchSource,
    fingerprint: &str,
    previous: Snapshot,
    snapshot: Snapshot,
    now: &str,
    now_epoch: i64,
    report: &mut PollReport,
) -> Result<(), String> {
    let changes = scan::diff(&previous, &snapshot);
    if changes.is_empty() {
        let raw = Json::object(vec![
            ("source_id", Json::string(&source.id)),
            ("watcher_kind", Json::string(source.kind.as_str())),
            ("source_fingerprint", Json::string(fingerprint)),
            ("observed_at", Json::string(now)),
            ("item_count", Json::from(snapshot.len())),
            (
                "snapshot_digest",
                Json::string(scan::snapshot_digest(&snapshot)),
            ),
            ("changed_count", Json::from(0u64)),
            ("wake_required", Json::from(false)),
            ("status", Json::string("checked")),
        ]);
        let stored = state::append(store, state::WATCH_CHECKED, raw)?;
        records.push(stored);
        update_cursor(
            cursors,
            &source.id,
            fingerprint,
            now,
            now_epoch,
            Some(snapshot),
        );
        return Ok(());
    }
    record_diff(
        store,
        records,
        cursors,
        source,
        fingerprint,
        changes,
        snapshot,
        now,
        now_epoch,
        report,
    )
}

#[allow(clippy::too_many_arguments)]
fn record_diff(
    store: &Store,
    records: &mut Vec<Json>,
    cursors: &mut state::Cursors,
    source: &WatchSource,
    fingerprint: &str,
    changes: Vec<scan::Change>,
    snapshot: Snapshot,
    now: &str,
    now_epoch: i64,
    report: &mut PollReport,
) -> Result<(), String> {
    let diff_id = state::next_diff_id(&source.id, now);
    let changed_count = changes.len() as u64;
    let wake_required = changed_count >= source.wake_bar;
    let change_json: Vec<Json> = changes.iter().map(scan::Change::to_json).collect();
    let raw = Json::object(vec![
        ("source_id", Json::string(&source.id)),
        ("watcher_kind", Json::string(source.kind.as_str())),
        ("source_fingerprint", Json::string(fingerprint)),
        ("observed_at", Json::string(now)),
        ("diff_id", Json::string(&diff_id)),
        ("changed_count", Json::from(changed_count)),
        (
            "bar",
            Json::object(vec![("min_changed_items", Json::from(source.wake_bar))]),
        ),
        ("wake_required", Json::from(wake_required)),
        ("changes", Json::Array(change_json.clone())),
        ("snapshot", scan::snapshot_json(&snapshot)),
        ("status", Json::string("diff")),
    ]);
    let stored = state::append(store, state::WATCH_DIFF, raw)?;
    let seq = store_seq(&stored);
    records.push(stored);
    update_cursor(
        cursors,
        &source.id,
        fingerprint,
        now,
        now_epoch,
        Some(snapshot),
    );
    report
        .events
        .push(event(&source.id, "diff", Some(&diff_id), seq));
    if wake_required {
        report.wakes.push(WatchWake {
            source_id: source.id.clone(),
            source_kind: source.kind.as_str().to_string(),
            bot_id: source.bot_id.clone(),
            source_fingerprint: fingerprint.to_string(),
            diff_id,
            diff_record: seq,
            changes: change_json,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn record_error(
    store: &Store,
    records: &mut Vec<Json>,
    cursors: &mut state::Cursors,
    source: &WatchSource,
    fingerprint: &str,
    detail: &str,
    now: &str,
    now_epoch: i64,
    report: &mut PollReport,
) -> Result<(), String> {
    let raw = Json::object(vec![
        ("source_id", Json::string(&source.id)),
        ("watcher_kind", Json::string(source.kind.as_str())),
        ("source_fingerprint", Json::string(fingerprint)),
        ("observed_at", Json::string(now)),
        ("detail", Json::string(detail)),
        ("status", Json::string("error")),
    ]);
    let stored = state::append(store, state::WATCH_ERROR, raw)?;
    let seq = store_seq(&stored);
    records.push(stored);
    let snapshot = cursors
        .get(&source.id)
        .filter(|cursor| cursor.config_fingerprint == fingerprint)
        .and_then(|cursor| cursor.snapshot.clone());
    update_cursor(cursors, &source.id, fingerprint, now, now_epoch, snapshot);
    report
        .events
        .push(event(&source.id, "error", Some(detail), seq));
    Ok(())
}

fn update_cursor(
    cursors: &mut state::Cursors,
    source_id: &str,
    fingerprint: &str,
    now: &str,
    now_epoch: i64,
    snapshot: Option<Snapshot>,
) {
    cursors.insert(
        source_id.to_string(),
        SourceCursor {
            config_fingerprint: fingerprint.to_string(),
            observed_at: now.to_string(),
            observed_epoch: now_epoch,
            snapshot,
        },
    );
}

fn event(source_id: &str, status: &str, detail: Option<&str>, store_seq: u64) -> Json {
    Json::object(vec![
        ("kind", Json::string("watcher")),
        ("subject", Json::string(source_id)),
        ("status", Json::string(status)),
        ("detail", Json::from(detail.map(str::to_string))),
        ("store_seq", Json::from(store_seq)),
    ])
}

fn store_seq(record: &Json) -> u64 {
    record.get("store_seq").and_then(Json::as_u64).unwrap_or(0)
}
