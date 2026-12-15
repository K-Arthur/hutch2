use crate::json::Json;
use crate::store::{Total, run_total};

use super::clock::parse_utc;
use super::digest::DigestWindow;
use super::records;

pub(super) struct RunDigest {
    pub item: Json,
    pub total: Total,
    pub unknown: bool,
}

pub(super) fn in_window(run_records: &[&Json], window: &DigestWindow) -> Result<bool, String> {
    let started = run_records
        .iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("run.started"))
        .and_then(|record| record.get("occurred_at"))
        .and_then(Json::as_str)
        .ok_or_else(|| "run.started record has no occurred_at".to_string())?;
    let start = parse_utc(started)?;
    if start > window.end_epoch {
        return Ok(false);
    }
    match ended_at(run_records)? {
        Some(end) => Ok(end >= window.start_epoch),
        None => Ok(true),
    }
}

fn ended_at(run_records: &[&Json]) -> Result<Option<i64>, String> {
    let ended = run_records
        .iter()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("run.ended"));
    match ended {
        Some(record) => {
            let stamp = record
                .get("payload")
                .and_then(|payload| payload.get("ended_at"))
                .and_then(Json::as_str)
                .ok_or_else(|| "run.ended has no ended_at".to_string())?;
            Ok(Some(parse_utc(stamp)?))
        }
        None => Ok(None),
    }
}

pub(super) fn build_run(
    run_id: &str,
    start: &Json,
    run_records: &[&Json],
    now: &str,
) -> Result<RunDigest, String> {
    let payload = start
        .get("payload")
        .ok_or_else(|| "run.started has no payload".to_string())?;
    let ended = run_records
        .iter()
        .copied()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("run.ended"));
    let interrupted = run_records
        .iter()
        .copied()
        .find(|record| record.get("type").and_then(Json::as_str) == Some("run.interrupted"));
    let state = run_state(run_records, ended, interrupted, run_id, now);
    let owned: Vec<Json> = run_records.iter().map(|record| (*record).clone()).collect();
    let total = run_total(&owned, run_id);
    let mut entries = header(run_id, start, payload, ended, state);
    add_run_body(&mut entries, ended, interrupted, run_records, &total);
    Ok(RunDigest {
        item: Json::object(entries),
        unknown: !total.pricing_available(),
        total,
    })
}

fn header(
    run_id: &str,
    start: &Json,
    payload: &Json,
    ended: Option<&Json>,
    state: String,
) -> Vec<(&'static str, Json)> {
    vec![
        ("run_id", Json::string(run_id)),
        (
            "bot_id",
            payload
                .get("bot_id")
                .cloned()
                .unwrap_or(Json::string("unknown")),
        ),
        (
            "prompt",
            payload.get("prompt").cloned().unwrap_or(Json::string("")),
        ),
        (
            "origin",
            start
                .get("source")
                .and_then(|source| source.get("ref"))
                .cloned()
                .unwrap_or(Json::Null),
        ),
        ("state", Json::string(state)),
        (
            "stop_reason",
            ended
                .and_then(|record| record.get("payload"))
                .and_then(|payload| payload.get("stop_reason"))
                .cloned()
                .unwrap_or(Json::Null),
        ),
        (
            "started_at",
            start.get("occurred_at").cloned().unwrap_or(Json::Null),
        ),
        (
            "ended_at",
            ended
                .and_then(|record| record.get("payload"))
                .and_then(|payload| payload.get("ended_at"))
                .cloned()
                .unwrap_or(Json::Null),
        ),
    ]
}

fn add_run_body(
    entries: &mut Vec<(&'static str, Json)>,
    ended: Option<&Json>,
    interrupted: Option<&Json>,
    run_records: &[&Json],
    total: &Total,
) {
    entries.push((
        "content",
        ended
            .and_then(|record| record.get("payload"))
            .and_then(|payload| payload.get("content"))
            .cloned()
            .unwrap_or(Json::Null),
    ));
    entries.push(("tool_calls", Json::Array(tool_calls(run_records))));
    entries.push(("spent", spend_json(total)));
    entries.push((
        "records",
        Json::Array(
            run_records
                .iter()
                .map(|record| Json::from(records::store_seq(record)))
                .collect(),
        ),
    ));
    if let Some(detail) = interrupted
        .and_then(|record| record.get("payload"))
        .and_then(|payload| payload.get("detail"))
        .and_then(Json::as_str)
    {
        entries.push(("interrupted_detail", Json::string(detail)));
    }
}

fn run_state(
    run_records: &[&Json],
    ended: Option<&Json>,
    interrupted: Option<&Json>,
    run_id: &str,
    now: &str,
) -> String {
    if let Some(ended) = ended {
        let stop_reason = ended
            .get("payload")
            .and_then(|payload| payload.get("stop_reason"))
            .and_then(Json::as_str)
            .unwrap_or("error");
        let source_ref = ended
            .get("source")
            .and_then(|source| source.get("ref"))
            .and_then(Json::as_str)
            .unwrap_or("");
        return match (stop_reason, source_ref) {
            ("error", "supervisor:interrupted") => "interrupted".to_string(),
            ("end_turn", _) => "completed".to_string(),
            ("cancelled", _) => "cancelled".to_string(),
            _ => "failed".to_string(),
        };
    }
    if interrupted.is_some() {
        return "interrupted".to_string();
    }
    if pending_approval(run_records, run_id, now) {
        return "waiting_approval".to_string();
    }
    "running".to_string()
}

fn pending_approval(run_records: &[&Json], run_id: &str, now: &str) -> bool {
    let owned: Vec<Json> = run_records.iter().map(|record| (*record).clone()).collect();
    crate::policy::project_approvals(&owned, now)
        .iter()
        .any(|approval| {
            approval.run_id == run_id && approval.state == crate::policy::ApprovalState::Pending
        })
}

fn tool_calls(run_records: &[&Json]) -> Vec<Json> {
    run_records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("tool.executed"))
        .filter_map(|record| {
            let payload = record.get("payload")?;
            Some(Json::object(vec![
                (
                    "tool_call_id",
                    payload.get("tool_call_id").cloned().unwrap_or(Json::Null),
                ),
                (
                    "tool_name",
                    payload.get("tool_name").cloned().unwrap_or(Json::Null),
                ),
                (
                    "status",
                    payload.get("status").cloned().unwrap_or(Json::Null),
                ),
                ("store_seq", Json::from(records::store_seq(record))),
            ]))
        })
        .collect()
}

fn spend_json(total: &Total) -> Json {
    Json::object(vec![
        ("known", Json::from(total.pricing_available())),
        (
            "amount_usd",
            match total.spent_usd() {
                Some(value) => Json::from(value),
                None => Json::Null,
            },
        ),
        (
            "basis",
            Json::string(if total.pricing_available() {
                "hutch_computed"
            } else {
                "unknown"
            }),
        ),
        ("priced_tokens", Json::from(total.priced_tokens)),
        ("unpriced_tokens", Json::from(total.unpriced_tokens)),
        ("pricing_available", Json::from(total.pricing_available())),
        ("ticks", Json::from(total.ticks)),
    ])
}
