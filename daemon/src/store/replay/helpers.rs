use crate::json::Json;
use crate::store::record::{Direction, EventType, RecordDraft, Source, SourceKind};
use crate::store::{Store, StoreError};

use super::ReplayState;

pub(super) fn append(
    state: &ReplayState,
    store: &Store,
    event_type: EventType,
    record: &Json,
    payload: Json,
) -> Result<(), StoreError> {
    let mut draft = RecordDraft::new(
        event_type,
        run_id(record)?,
        ts(record)?,
        source(record)?,
        payload,
    );
    draft.session_id = Some(state.context.session_id.clone());
    store.append(draft)?;
    Ok(())
}

pub(super) fn source_label(record: &Json) -> Result<String, StoreError> {
    let source = field(record, "source")?;
    let stream = source
        .get("stream")
        .and_then(Json::as_str)
        .ok_or_else(|| StoreError::Invalid("S0.4 source has no stream".to_string()))?;
    let seq = source.get("seq").and_then(Json::as_u64).unwrap_or(0);
    let direction = source
        .get("direction")
        .and_then(Json::as_str)
        .unwrap_or("-");
    Ok(format!("{stream}:{seq}:{direction}"))
}

pub(super) fn source(record: &Json) -> Result<Source, StoreError> {
    let value = field(record, "source")?;
    let stream = value
        .get("stream")
        .and_then(Json::as_str)
        .ok_or_else(|| StoreError::Invalid("S0.4 source has no stream".to_string()))?;
    let kind = if stream.starts_with("acp") {
        SourceKind::Acp
    } else if stream.starts_with("zeroclaw.costs") || stream.starts_with("costs") {
        SourceKind::ZeroclawLedger
    } else {
        SourceKind::Hutch
    };
    let seq = value.get("seq").and_then(Json::as_u64);
    let direction = match value.get("direction").and_then(Json::as_str) {
        Some("in") => Some(Direction::In),
        Some("out") => Some(Direction::Out),
        _ => None,
    };
    Ok(Source {
        kind,
        reference: format!("{stream}:{}", seq.unwrap_or(0)),
        seq,
        direction,
    })
}

pub(super) fn target_for(tool: &str, summary: &str) -> (&'static str, String, Option<String>) {
    if tool == "http_request"
        && let Some(url) = after(summary, "url: ")
    {
        return ("url", url.to_string(), Some(url.to_string()));
    }
    if let Some(command) = after(summary, "command: ") {
        return ("command", command.to_string(), Some(command.to_string()));
    }
    ("other", summary.to_string(), None)
}

fn after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    text.split_once(marker).map(|(_, rest)| rest.trim())
}

pub(super) fn class_for_tool(tool: &str) -> &'static str {
    match tool {
        "http_request" => "send",
        "shell" => "delete",
        _ => "other",
    }
}

pub(super) fn map_options(value: Option<&Json>) -> Vec<String> {
    let mut options = Vec::new();
    for item in value.and_then(Json::as_array).unwrap_or(&[]) {
        let mapped = match item.get("kind").and_then(Json::as_str) {
            Some("allow_once") => "approve_once",
            Some("allow_always") => "approve_class",
            Some("reject_once") | Some("reject_always") => "deny",
            _ => continue,
        };
        if !options.iter().any(|value| value == mapped) {
            options.push(mapped.to_string());
        }
    }
    options
}

pub(super) fn map_decision(decision: &str) -> Result<&'static str, StoreError> {
    match decision {
        "approve" | "approve_once" | "allow_once" => Ok("approve_once"),
        "approve_always" | "approve_class" | "allow_always" => Ok("approve_class"),
        "deny" | "reject_once" | "reject_always" => Ok("deny"),
        other => Err(StoreError::Invalid(format!(
            "S0.4 approval decision {other} is unknown"
        ))),
    }
}

pub(super) fn command_from_input(raw_input: Option<&Json>) -> (Option<String>, Option<String>) {
    let Some(input) = raw_input else {
        return (None, None);
    };
    if let Some(command) = input.get("command").and_then(Json::as_str) {
        return (Some(command.to_string()), Some(command.to_string()));
    }
    if let Some(url) = input.get("url").and_then(Json::as_str) {
        return (Some(url.to_string()), Some(url.to_string()));
    }
    (None, None)
}

pub(super) fn data(record: &Json) -> Result<&Json, StoreError> {
    record
        .get("data")
        .ok_or_else(|| StoreError::Invalid("S0.4 event has no data".to_string()))
}

pub(super) fn field<'a>(value: &'a Json, key: &str) -> Result<&'a Json, StoreError> {
    value
        .get(key)
        .ok_or_else(|| StoreError::Invalid(format!("S0.4 event is missing {key}")))
}

pub(super) fn string<'a>(value: &'a Json, key: &str) -> Result<&'a str, StoreError> {
    value
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| StoreError::Invalid(format!("S0.4 event is missing {key}")))
}

pub(super) fn u64(value: &Json, key: &str) -> Result<u64, StoreError> {
    value
        .get(key)
        .and_then(Json::as_u64)
        .ok_or_else(|| StoreError::Invalid(format!("S0.4 event is missing {key}")))
}

pub(super) fn scalar_string(value: &Json, key: &str) -> Result<String, StoreError> {
    match value.get(key) {
        Some(Json::String(text)) => Ok(text.clone()),
        Some(Json::Int(number)) => Ok(number.to_string()),
        _ => Err(StoreError::Invalid(format!("S0.4 event is missing {key}"))),
    }
}

pub(super) fn run_id(record: &Json) -> Result<&str, StoreError> {
    record
        .get("run_id")
        .and_then(Json::as_str)
        .ok_or_else(|| StoreError::Invalid("S0.4 event has no run_id".to_string()))
}

pub(super) fn ts(record: &Json) -> Result<&str, StoreError> {
    record
        .get("ts")
        .and_then(Json::as_str)
        .ok_or_else(|| StoreError::Invalid("S0.4 event has no ts".to_string()))
}
