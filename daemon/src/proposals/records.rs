use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::Json;
use crate::policy::Approval;
use crate::store::Store;
use crate::time::{now_rfc3339, unix_millis};

pub const SOURCE: &str = "hutch:proposals";

static PROPOSAL_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn new_proposal_id() -> String {
    format!(
        "proposal-{}-{}",
        unix_millis(),
        PROPOSAL_COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

pub fn append_proposed(store: &Store, run_id: &str, raw: Json) -> Result<Json, String> {
    store
        .append_unmapped(run_id, SOURCE, "skill or memory proposal", raw)
        .map_err(|error| error.to_string())
}

pub fn find_proposed(store: &Store, proposal_id: &str) -> Result<Option<Json>, String> {
    let records = store.records().map_err(|error| error.to_string())?;
    Ok(find_in_records(&records, proposal_id))
}

pub fn find_in_records(records: &[Json], proposal_id: &str) -> Option<Json> {
    records.iter().find_map(|record| {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some(SOURCE)
        {
            return None;
        }
        let raw = record.get("raw")?;
        if raw.get("event").and_then(Json::as_str) == Some("proposed")
            && raw.get("proposal_id").and_then(Json::as_str) == Some(proposal_id)
        {
            return Some(raw.clone());
        }
        None
    })
}

pub fn dispose_for_approval(
    store: &Store,
    approval: &Approval,
    disposition: &str,
    detail: &str,
) -> Result<(), String> {
    if !approval.is_proposal() {
        return Ok(());
    }
    let proposed = find_proposed(store, &approval.source_approval_id)?
        .ok_or_else(|| format!("proposal record missing for approval {}", approval.id))?;
    append_disposed(store, &proposed, &approval.id, disposition, detail)
}

pub fn append_disposed(
    store: &Store,
    proposed: &Json,
    approval_id: &str,
    disposition: &str,
    detail: &str,
) -> Result<(), String> {
    let proposal_id = field(proposed, "proposal_id")
        .ok_or_else(|| "proposal record has no proposal_id".to_string())?;
    if is_disposed(store, &proposal_id)? {
        return Ok(());
    }
    let run_id = field(proposed, "run_id").unwrap_or_default();
    let raw = Json::object(vec![
        ("event", Json::string("disposed")),
        ("proposal_id", Json::string(&proposal_id)),
        ("approval_id", Json::string(approval_id)),
        ("run_id", Json::string(&run_id)),
        ("kind", Json::from(field(proposed, "kind"))),
        ("target", Json::from(field(proposed, "target"))),
        ("disposition", Json::string(disposition)),
        ("detail", Json::string(detail)),
        ("disposed_at", Json::string(now_rfc3339())),
    ]);
    store
        .append_unmapped(&run_id, SOURCE, "proposal disposed", raw)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn is_disposed(store: &Store, proposal_id: &str) -> Result<bool, String> {
    let records = store.records().map_err(|error| error.to_string())?;
    Ok(records.iter().any(|record| {
        record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
            && record.get("source").and_then(Json::as_str) == Some(SOURCE)
            && record
                .get("raw")
                .and_then(|raw| raw.get("event"))
                .and_then(Json::as_str)
                == Some("disposed")
            && record
                .get("raw")
                .and_then(|raw| raw.get("proposal_id"))
                .and_then(Json::as_str)
                == Some(proposal_id)
    }))
}

pub fn field(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

pub fn optional_field(value: &Json, key: &str) -> Option<String> {
    match value.get(key) {
        Some(Json::String(text)) => Some(text.clone()),
        _ => None,
    }
}

pub fn field_bool(value: &Json, key: &str) -> bool {
    value.get(key).and_then(Json::as_bool).unwrap_or(false)
}
