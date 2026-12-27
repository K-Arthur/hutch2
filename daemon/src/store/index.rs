use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::json::{self, Json};
use crate::time::now_rfc3339;

use super::record::{EventType, RecordDraft};
use super::rollup::add_cost;
use super::validate;
use super::{Inner, SCHEMA_VERSION, StoreError, Total};

const SYNC_INTERVAL: Duration = Duration::from_millis(250);

pub(super) fn append_locked(inner: &mut Inner, draft: RecordDraft) -> Result<Json, StoreError> {
    if let Some(message) = inner.failed.clone() {
        return Err(StoreError::Invalid(message));
    }
    if draft.run_id.is_none() && !draft.event_type.is_store_scoped() {
        return Err(StoreError::Invalid(format!(
            "{} must carry a run_id",
            draft.event_type.as_str()
        )));
    }
    if draft.run_id.is_none() && draft.run_seq.is_some() {
        return Err(StoreError::Invalid(
            "a store-scoped record cannot carry a run_seq".to_string(),
        ));
    }
    if let Some(run_id) = draft.run_id.as_deref() {
        match draft.event_type {
            EventType::RunStarted if inner.started.contains(run_id) => {
                return Err(StoreError::DuplicateRunStart(run_id.to_string()));
            }
            EventType::RunEnded if inner.ended.contains(run_id) => {
                return Err(StoreError::AlreadyEnded(run_id.to_string()));
            }
            EventType::RunEnded if !inner.started.contains(run_id) => {
                return Err(StoreError::UnknownRun(run_id.to_string()));
            }
            _ => {}
        }
    }
    let run_seq = match draft.run_id.as_deref() {
        Some(run_id) => Some(next_run_seq(inner, run_id, draft.run_seq)?),
        None => None,
    };
    let store_seq = inner.seq + 1;
    let event_id = format!("evt-{store_seq:06}");
    let recorded_at = now_rfc3339();
    let event = draft.to_json(store_seq, run_seq, &event_id, &recorded_at);
    validate::validate_event(&event).map_err(StoreError::Invalid)?;
    let stored = write_record(inner, &event)?;
    inner.seq = store_seq;
    if let Some(run_id) = draft.run_id.as_deref() {
        let run_seq = run_seq.ok_or_else(|| {
            StoreError::Invalid(format!("run {run_id} has no run_seq allocation"))
        })?;
        inner.run_seq.insert(run_id.to_string(), run_seq);
        index_run_state(inner, run_id, draft.event_type, &draft.payload);
    }
    Ok(stored)
}

fn index_run_state(inner: &mut Inner, run_id: &str, event_type: EventType, payload: &Json) {
    match event_type {
        EventType::RunStarted => {
            inner.started.insert(run_id.to_string());
        }
        EventType::RunEnded => {
            inner.ended.insert(run_id.to_string());
        }
        EventType::BudgetTick => {
            if let Some(cost) = payload.get("cost") {
                let total = inner.totals.get(run_id).copied().unwrap_or_else(Total::new);
                inner
                    .totals
                    .insert(run_id.to_string(), add_cost(total, cost));
            }
        }
        _ => {}
    }
}

pub(super) fn append_unmapped_locked(
    inner: &mut Inner,
    run_id: &str,
    source: &str,
    reason: &str,
    raw: Json,
) -> Result<Json, StoreError> {
    if let Some(message) = inner.failed.clone() {
        return Err(StoreError::Invalid(message));
    }
    let run_seq = next_run_seq(inner, run_id, None)?;
    let store_seq = inner.seq + 1;
    let record = Json::object(vec![
        ("schema_version", Json::string(SCHEMA_VERSION)),
        ("store_seq", Json::from(store_seq)),
        ("run_id", Json::string(run_id)),
        ("run_seq", Json::from(run_seq)),
        ("record_kind", Json::string("unmapped")),
        ("source", Json::string(source)),
        ("reason", Json::string(reason)),
        ("raw", raw),
        ("mapped", Json::from(false)),
        ("recorded_at", Json::string(now_rfc3339())),
    ]);
    validate::validate_unmapped(&record).map_err(StoreError::Invalid)?;
    let stored = write_record(inner, &record)?;
    inner.seq = store_seq;
    inner.run_seq.insert(run_id.to_string(), run_seq);
    Ok(stored)
}

pub(super) fn append_session_unmapped_locked(
    inner: &mut Inner,
    session_id: &str,
    source: &str,
    reason: &str,
    raw: Json,
) -> Result<Json, StoreError> {
    if let Some(message) = inner.failed.clone() {
        return Err(StoreError::Invalid(message));
    }
    let store_seq = inner.seq + 1;
    let record = Json::object(vec![
        ("schema_version", Json::string(SCHEMA_VERSION)),
        ("store_seq", Json::from(store_seq)),
        ("session_id", Json::string(session_id)),
        ("record_kind", Json::string("unmapped")),
        ("source", Json::string(source)),
        ("reason", Json::string(reason)),
        ("raw", raw),
        ("mapped", Json::from(false)),
        ("recorded_at", Json::string(now_rfc3339())),
    ]);
    validate::validate_unmapped(&record).map_err(StoreError::Invalid)?;
    let stored = write_record(inner, &record)?;
    inner.seq = store_seq;
    Ok(stored)
}

fn next_run_seq(inner: &Inner, run_id: &str, requested: Option<u32>) -> Result<u32, StoreError> {
    let current = inner.run_seq.get(run_id).copied().unwrap_or(0);
    match requested {
        Some(value) if value > current => Ok(value),
        Some(_) => Err(StoreError::Invalid(format!(
            "run_seq must advance for {run_id}"
        ))),
        None => current
            .checked_add(1)
            .ok_or_else(|| StoreError::Invalid("run_seq overflow".to_string())),
    }
}

fn write_record(inner: &mut Inner, record: &Json) -> Result<Json, StoreError> {
    let mut line = record.to_string();
    line.push('\n');
    if let Err(source) = inner.file.write_all(line.as_bytes()) {
        return Err(append_failed(inner, source));
    }
    inner.read_offset += line.len() as u64;
    let boundary = matches!(
        record.get("type").and_then(Json::as_str),
        Some("run.ended" | "run.interrupted")
    );
    if (boundary || inner.last_sync.elapsed() >= SYNC_INTERVAL)
        && let Err(source) = sync_locked(inner)
    {
        inner.failed = Some(
            "transcript store is unavailable after a failed append; reopen it to continue"
                .to_string(),
        );
        return Err(StoreError::Io {
            context: "sync transcript record".to_string(),
            source,
        });
    }
    let stored: Json = json::parse(line.trim_end_matches('\n'))?;
    observe_record(inner, stored.clone());
    Ok(stored)
}

fn append_failed(inner: &mut Inner, source: std::io::Error) -> StoreError {
    inner.failed = Some(
        "transcript store is unavailable after a failed append; reopen it to continue".to_string(),
    );
    StoreError::Io {
        context: "append transcript record".to_string(),
        source,
    }
}

pub(super) fn sync_locked(inner: &mut Inner) -> std::io::Result<()> {
    inner.file.sync_data()?;
    inner.last_sync = Instant::now();
    Ok(())
}

fn observe_record(inner: &mut Inner, record: Json) {
    inner.approvals.observe(&record);
    index_scheduler_record(inner, &record);
    inner.run_index.observe(&record);
    inner.spend.observe(&record);
    let record = Arc::new(record);
    inner.conversations.observe(&record);
    inner.records.push_shared(record);
}

pub(super) fn index_text(inner: &mut Inner, text: &str) -> Result<(), StoreError> {
    if !text.is_empty() && !text.ends_with('\n') {
        return Err(StoreError::Invalid(
            "transcript ends with a partial record".to_string(),
        ));
    }
    ingest_lines(inner, text)
}

pub(super) fn ingest_lines(inner: &mut Inner, text: &str) -> Result<(), StoreError> {
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let record: Json = json::parse(line)?;
        index_record(inner, record)?;
    }
    Ok(())
}

fn index_record(inner: &mut Inner, record: Json) -> Result<(), StoreError> {
    let store_seq = record
        .get("store_seq")
        .and_then(Json::as_u64)
        .ok_or_else(|| StoreError::Invalid("record has no store_seq".to_string()))?;
    if record.get("type").is_some() {
        validate::validate_event(&record).map_err(StoreError::Invalid)?;
    } else {
        validate::validate_unmapped(&record).map_err(StoreError::Invalid)?;
    }
    index_record_state(inner, &record, store_seq);
    observe_record(inner, record);
    Ok(())
}

fn index_record_state(inner: &mut Inner, record: &Json, store_seq: u64) {
    inner.seq = inner.seq.max(store_seq);
    let Some(run_id) = record.get("run_id").and_then(Json::as_str) else {
        return;
    };
    let Some(run_seq) = record.get("run_seq").and_then(Json::as_u32) else {
        return;
    };
    let entry = inner.run_seq.entry(run_id.to_string()).or_insert(0);
    *entry = (*entry).max(run_seq);
    match record.get("type").and_then(Json::as_str) {
        Some("run.started") => {
            inner.started.insert(run_id.to_string());
        }
        Some("run.ended") => {
            inner.ended.insert(run_id.to_string());
        }
        Some("budget.tick") => {
            if let Some(cost) = record
                .get("payload")
                .and_then(|payload| payload.get("cost"))
            {
                let total = inner.totals.get(run_id).copied().unwrap_or_else(Total::new);
                inner
                    .totals
                    .insert(run_id.to_string(), add_cost(total, cost));
            }
        }
        Some(_) | None => {}
    }
}

fn index_scheduler_record(inner: &mut Inner, record: &Json) {
    if record.get("record_kind").and_then(Json::as_str) != Some("unmapped") {
        return;
    }
    if matches!(
        record.get("source").and_then(Json::as_str),
        Some("hutch:scheduler" | "hutch:watcher" | "hutch:digest" | "hutch:brief")
    ) {
        inner.scheduler_records.push(record.clone());
    }
}
