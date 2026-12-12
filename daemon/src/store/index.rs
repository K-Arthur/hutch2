use std::io::Write;

use crate::json::{self, Json};
use crate::time::now_rfc3339;

use super::record::{EventType, RecordDraft};
use super::rollup::add_cost;
use super::validate;
use super::{Inner, StoreError, Total};

pub(super) fn append_locked(inner: &mut Inner, draft: RecordDraft) -> Result<Json, StoreError> {
    if let Some(message) = inner.failed.clone() {
        return Err(StoreError::Invalid(message));
    }
    match draft.event_type {
        EventType::RunStarted if inner.started.contains(&draft.run_id) => {
            return Err(StoreError::DuplicateRunStart(draft.run_id));
        }
        EventType::RunEnded if inner.ended.contains(&draft.run_id) => {
            return Err(StoreError::AlreadyEnded(draft.run_id));
        }
        EventType::RunEnded if !inner.started.contains(&draft.run_id) => {
            return Err(StoreError::UnknownRun(draft.run_id));
        }
        _ => {}
    }
    let run_seq = next_run_seq(inner, &draft.run_id, draft.run_seq)?;
    let store_seq = inner.seq + 1;
    let event_id = format!("evt-{store_seq:06}");
    let recorded_at = now_rfc3339();
    let event = draft.to_json(store_seq, run_seq, &event_id, &recorded_at);
    validate::validate_event(&event).map_err(StoreError::Invalid)?;
    write_record(inner, &event)?;
    inner.seq = store_seq;
    inner.run_seq.insert(draft.run_id.clone(), run_seq);
    if draft.event_type == EventType::RunStarted {
        inner.started.insert(draft.run_id.clone());
    }
    if draft.event_type == EventType::RunEnded {
        inner.ended.insert(draft.run_id.clone());
    }
    if draft.event_type == EventType::BudgetTick
        && let Some(cost) = draft.payload.get("cost")
    {
        let total = inner
            .totals
            .get(&draft.run_id)
            .copied()
            .unwrap_or_else(Total::new);
        inner
            .totals
            .insert(draft.run_id.clone(), add_cost(total, cost));
    }
    Ok(event)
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
        ("schema_version", Json::string("1.0.0")),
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
    write_record(inner, &record)?;
    inner.seq = store_seq;
    inner.run_seq.insert(run_id.to_string(), run_seq);
    Ok(record)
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

fn write_record(inner: &mut Inner, record: &Json) -> Result<(), StoreError> {
    let outcome = writeln!(inner.file, "{record}")
        .and_then(|_| inner.file.flush())
        .and_then(|_| inner.file.sync_data());
    if let Err(source) = outcome {
        inner.failed = Some(
            "transcript store is unavailable after a failed append; reopen it to continue"
                .to_string(),
        );
        return Err(StoreError::Io {
            context: "append transcript record".to_string(),
            source,
        });
    }
    Ok(())
}

pub(super) fn index_text(inner: &mut Inner, text: &str) -> Result<(), StoreError> {
    if !text.is_empty() && !text.ends_with('\n') {
        return Err(StoreError::Invalid(
            "transcript ends with a partial record".to_string(),
        ));
    }
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let record: Json = json::parse(line)?;
        index_record(inner, &record)?;
    }
    Ok(())
}

fn index_record(inner: &mut Inner, record: &Json) -> Result<(), StoreError> {
    let store_seq = record
        .get("store_seq")
        .and_then(Json::as_u64)
        .ok_or_else(|| StoreError::Invalid("record has no store_seq".to_string()))?;
    let run_id = record
        .get("run_id")
        .and_then(Json::as_str)
        .ok_or_else(|| StoreError::Invalid("record has no run_id".to_string()))?;
    let run_seq = record
        .get("run_seq")
        .and_then(Json::as_u32)
        .ok_or_else(|| StoreError::Invalid("record has no run_seq".to_string()))?;
    if record.get("type").is_some() {
        validate::validate_event(record).map_err(StoreError::Invalid)?;
    } else {
        validate::validate_unmapped(record).map_err(StoreError::Invalid)?;
    }
    inner.seq = inner.seq.max(store_seq);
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
    Ok(())
}

pub(super) fn parse_records(text: &str) -> Result<Vec<Json>, StoreError> {
    let mut records = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        records.push(json::parse(line)?);
    }
    Ok(records)
}
