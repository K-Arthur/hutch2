//! A run's browser steps for its Screen tab (Figma AH05): one row per
//! browser call, in order, with what Hutch judged it to be and what came of
//! it, read from the run's own records. Level 0 takes no pictures, so every
//! row is text.

use crate::json::Json;
use crate::store::RunDetail;

const BRIDGE_TOOL: &str = "hutch.computer_";
const BRIDGE_SOURCE: &str = "hutch:agent-bridge";
const COMPUTER_SOURCE: &str = "hutch:computer";

fn text<'a>(value: &'a Json, path: &[&str]) -> Option<&'a str> {
    let mut at = value;
    for key in path {
        at = at.get(key)?;
    }
    at.as_str()
}

fn outcome(detail: &RunDetail, call_id: &str) -> (&'static str, Option<String>) {
    let Some(call) = detail
        .tool_calls
        .iter()
        .find(|call| call.tool_call_id == call_id)
    else {
        return ("running", None);
    };
    let approval = call.approval.as_ref().map(|a| a.approval_id.clone());
    let state = match call.receipt.as_ref().map(|r| r.outcome.as_str()) {
        Some("executed") => "done",
        Some("failed") => "failed",
        Some(_) => "refused",
        None if call.approval.as_ref().is_some_and(|a| a.decision.is_none()) => "waiting",
        None => "running",
    };
    (state, approval)
}

fn step(detail: &RunDetail, event: &Json) -> Option<(u64, Json)> {
    let payload = event.get("payload")?;
    let tool = text(payload, &["tool_name"])?.strip_prefix("hutch.")?;
    if !tool.starts_with("computer_") {
        return None;
    }
    let call_id = text(payload, &["tool_call_id"]).unwrap_or("");
    let (state, approval) = outcome(detail, call_id);
    let seq = event.get("store_seq").and_then(Json::as_u64).unwrap_or(0);
    Some((
        seq,
        Json::object(vec![
            ("kind", Json::string("step")),
            (
                "at",
                Json::from(text(event, &["occurred_at"]).map(str::to_string)),
            ),
            ("tool", Json::string(tool)),
            (
                "class",
                Json::from(text(payload, &["raw_input", "class"]).map(str::to_string)),
            ),
            (
                "sentence",
                Json::string(text(payload, &["raw_input", "card", "summary"]).unwrap_or(tool)),
            ),
            ("outcome", Json::string(state)),
            ("approval_id", Json::from(approval)),
        ]),
    ))
}

/// A refusal before the gate (a secret field, a ref Hutch never saw) or a
/// browser starting or closing.
fn note(record: &Json) -> Option<(u64, Json)> {
    let raw = record.get("raw")?;
    let seq = record.get("store_seq").and_then(Json::as_u64).unwrap_or(0);
    let at = text(record, &["recorded_at"]).map(str::to_string);
    let source = text(record, &["source"])?;
    let (kind, sentence) = if source == BRIDGE_SOURCE
        && text(raw, &["event"]) == Some("tool_refused")
        && text(raw, &["tool"]).is_some_and(|tool| tool.starts_with("computer_"))
    {
        (
            "skipped",
            format!("Skipped: {}", text(raw, &["reason"]).unwrap_or("refused")),
        )
    } else if source == COMPUTER_SOURCE {
        let reason = text(record, &["reason"]).unwrap_or("");
        if reason == "computer.session.state" {
            let state = text(raw, &["state"]).unwrap_or("");
            let change = text(raw, &["reason"]).unwrap_or("");
            let sentence = match (state, change) {
                ("agent_controlled", "start") => "The browser started",
                ("take_over", _) => "You took over the browser",
                ("agent_controlled", "handback") => {
                    "You handed the browser back; the page may have changed"
                }
                ("paused", _) => "You paused the browser",
                ("agent_controlled", "resume") => "You resumed the browser",
                ("closed", _) => "The browser closed",
                _ => "The browser's controller changed",
            };
            return Some((
                seq,
                Json::object(vec![
                    ("kind", Json::string("session")),
                    ("at", Json::from(at)),
                    ("sentence", Json::string(sentence)),
                ]),
            ));
        }
        match (reason, text(raw, &["why"])) {
            ("computer session started", _) => ("session", "The browser started".to_string()),
            (_, Some(why)) => ("session", format!("The browser closed: {why}")),
            _ => ("session", "The browser closed".to_string()),
        }
    } else {
        return None;
    };
    Some((
        seq,
        Json::object(vec![
            ("kind", Json::string(kind)),
            ("at", Json::from(at)),
            ("sentence", Json::string(sentence)),
        ]),
    ))
}

/// Every browser row of the run, oldest first.
pub fn screen(detail: &RunDetail) -> Json {
    let mut rows: Vec<(u64, Json)> = detail
        .events
        .iter()
        .filter(|event| text(event, &["type"]) == Some("tool.proposed"))
        .filter(|event| {
            text(event, &["payload", "tool_name"]).is_some_and(|name| name.starts_with(BRIDGE_TOOL))
        })
        .filter_map(|event| step(detail, event))
        .chain(detail.unmapped.iter().filter_map(note))
        .collect();
    rows.sort_by_key(|(seq, _)| *seq);
    Json::object(vec![
        ("run_id", Json::string(&detail.run.run_id)),
        ("private", Json::from(false)),
        ("pictures", Json::from(false)),
        (
            "rows",
            Json::Array(rows.into_iter().map(|(_, row)| row).collect()),
        ),
    ])
}
