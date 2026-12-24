use std::collections::HashSet;

use crate::json::Json;

use super::cost::{self, Total};
use super::join::{self, ToolCallJoin};
use super::projections::{self, ContextAccounting, RunOrigin};
use super::rollup::run_total;

#[derive(Clone, Debug)]
pub struct RunView {
    pub run_id: String,
    pub session_id: Option<String>,
    pub bot_id: String,
    pub backend: String,
    pub prompt: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub state: &'static str,
    pub terminal: bool,
    pub created_at: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub stop_reason: Option<String>,
    pub pending_approval_id: Option<String>,
    pub event_cursor: u32,
    pub cost: Total,
    pub origin: Option<RunOrigin>,
    pub execution_mode: String,
    pub verification: Option<Json>,
    pub persistent_state: Option<Json>,
}

impl RunView {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.run_id)),
            ("session_id", Json::from(self.session_id.clone())),
            ("bot_id", Json::string(&self.bot_id)),
            ("backend", Json::string(&self.backend)),
            ("state", Json::string(self.state)),
            ("terminal", Json::from(self.terminal)),
            ("prompt", Json::string(&self.prompt)),
            ("model", Json::from(self.model.clone())),
            ("provider", Json::from(self.provider.clone())),
            ("created_at", Json::string(&self.created_at)),
            ("started_at", Json::from(self.started_at.clone())),
            ("ended_at", Json::from(self.ended_at.clone())),
            ("stop_reason", Json::from(self.stop_reason.clone())),
            (
                "pending_approval_id",
                Json::from(self.pending_approval_id.clone()),
            ),
            ("event_cursor", Json::from(self.event_cursor)),
            ("cost", cost::money_json(&self.cost)),
            (
                "origin",
                self.origin
                    .as_ref()
                    .map(RunOrigin::to_json)
                    .unwrap_or(Json::Null),
            ),
            ("execution_mode", Json::string(&self.execution_mode)),
            (
                "verification",
                self.verification.clone().unwrap_or(Json::Null),
            ),
            (
                "persistent_state",
                self.persistent_state.clone().unwrap_or(Json::Null),
            ),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct RunDetail {
    pub run: RunView,
    pub events: Vec<Json>,
    pub unmapped: Vec<Json>,
    pub tool_calls: Vec<ToolCallJoin>,
    pub next_cursor: Option<u32>,
    pub context_accounting: Option<ContextAccounting>,
    pub run_cap_usd: Option<f64>,
}

impl RunDetail {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("run", self.run.to_json()),
            ("events", Json::Array(self.events.clone())),
            (
                "unmapped",
                Json::Array(self.unmapped.iter().map(unmapped_json).collect()),
            ),
            (
                "tool_calls",
                Json::Array(self.tool_calls.iter().map(ToolCallJoin::to_json).collect()),
            ),
            ("next_cursor", Json::from(self.next_cursor)),
            ("run_cap_usd", Json::from(self.run_cap_usd)),
            (
                "context_accounting",
                projections::context_accounting_json(self.context_accounting.as_ref()),
            ),
        ])
    }
}

pub fn project_run(records: &[Json], run_id: &str) -> Option<RunDetail> {
    let start = records.iter().find(|record| {
        record.get("type").and_then(Json::as_str) == Some("run.started")
            && record.get("run_id").and_then(Json::as_str) == Some(run_id)
    })?;
    let run = view_from_start(records, start)?;
    let mut events: Vec<Json> = records
        .iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("type").is_some()
        })
        .cloned()
        .collect();
    events.sort_by_key(|record| record.get("run_seq").and_then(Json::as_u32));
    let unmapped = records
        .iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
        })
        .cloned()
        .collect();
    let tool_calls = join::join_tool_calls(&events);
    Some(RunDetail {
        run,
        events,
        unmapped,
        tool_calls,
        next_cursor: None,
        context_accounting: projections::context_accounting(records, run_id),
        run_cap_usd: None,
    })
}

struct RunScan {
    event_cursor: u32,
    requested: Vec<(u32, String)>,
    decided: HashSet<String>,
    resolved: HashSet<String>,
    ended: Option<(String, String, String)>,
    verification: Option<Json>,
    persistent_steps: u32,
}

fn scan_run(records: &[Json], run_id: &str) -> RunScan {
    let mut scan = RunScan {
        event_cursor: 0,
        requested: Vec::new(),
        decided: HashSet::new(),
        resolved: HashSet::new(),
        ended: None,
        verification: None,
        persistent_steps: 0,
    };
    for record in records {
        if record.get("run_id").and_then(Json::as_str) != Some(run_id) {
            continue;
        }
        let run_seq = record.get("run_seq").and_then(Json::as_u32).unwrap_or(0);
        scan.event_cursor = scan.event_cursor.max(run_seq);
        match record.get("type").and_then(Json::as_str) {
            Some("approval.requested") => {
                if let Some(approval_id) = payload_field(record, "approval_id")
                    && !is_proposal_request(record)
                {
                    scan.requested.push((run_seq, approval_id.to_string()));
                }
            }
            Some("approval.decided") => {
                if let Some(approval_id) = payload_field(record, "approval_id") {
                    scan.decided.insert(approval_id.to_string());
                }
            }
            Some("approval.expired") | Some("approval.withdrawn") => {
                if let Some(approval_id) = payload_field(record, "approval_id") {
                    scan.resolved.insert(approval_id.to_string());
                }
            }
            Some("persistent.step") => {
                scan.persistent_steps = scan.persistent_steps.saturating_add(1)
            }
            Some("run.ended") => {
                let stop_reason = payload_field(record, "stop_reason").unwrap_or("error");
                let source = record
                    .get("source")
                    .and_then(|source| source.get("ref"))
                    .and_then(Json::as_str)
                    .unwrap_or("");
                let ended_at = payload_field(record, "ended_at").unwrap_or("");
                scan.verification = ended_verification(record);
                scan.ended = Some((
                    stop_reason.to_string(),
                    source.to_string(),
                    ended_at.to_string(),
                ));
            }
            _ => legacy_resolution(record, &mut scan.resolved),
        }
    }
    scan
}

pub(super) fn legacy_resolution(record: &Json, resolved: &mut HashSet<String>) {
    if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
        || record.get("source").and_then(Json::as_str) != Some("hutch:policy")
    {
        return;
    }
    let Some(raw) = record.get("raw") else {
        return;
    };
    let state = raw.get("state").and_then(Json::as_str);
    if state != Some("expired") && state != Some("withdrawn") {
        return;
    }
    if let Some(approval_id) = raw.get("approval_id").and_then(Json::as_str) {
        resolved.insert(approval_id.to_string());
    }
}

pub(super) fn is_proposal_request(record: &Json) -> bool {
    record
        .get("payload")
        .and_then(|payload| payload.get("action"))
        .and_then(|action| action.get("tool"))
        .and_then(Json::as_str)
        .is_some_and(|tool| tool.starts_with("proposal."))
}

pub(super) fn payload_field<'a>(record: &'a Json, key: &str) -> Option<&'a str> {
    record
        .get("payload")
        .and_then(|payload| payload.get(key))
        .and_then(Json::as_str)
}

fn view_from_start(records: &[Json], start: &Json) -> Option<RunView> {
    let run_id = start.get("run_id").and_then(Json::as_str)?.to_string();
    let payload = start.get("payload")?;
    let session_id = start
        .get("session_id")
        .and_then(Json::as_str)
        .map(str::to_string);
    let created_at = start
        .get("occurred_at")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string();
    let scan = scan_run(records, &run_id);
    let pending_approval_id = pending_approval_id(&scan);
    let (state, terminal, stop_reason, ended_at) = run_state(&scan, session_id.as_deref());
    let origin = projections::run_origin(records, &run_id, start);
    let execution_mode = payload
        .get("execution_mode")
        .and_then(Json::as_str)
        .unwrap_or("standard")
        .to_string();
    let persistent_state = persistent_state(payload.get("persistent"), scan.persistent_steps);
    Some(RunView {
        run_id: run_id.clone(),
        session_id: session_id.clone(),
        bot_id: string_field(payload, "bot_id"),
        backend: string_field(payload, "backend"),
        prompt: string_field(payload, "prompt"),
        model: Some(string_field(payload, "model")),
        provider: Some(string_field(payload, "provider")),
        state,
        terminal,
        created_at: created_at.clone(),
        started_at: session_id.map(|_| created_at.clone()),
        ended_at,
        stop_reason,
        pending_approval_id,
        event_cursor: scan.event_cursor,
        cost: run_total(records, &run_id),
        origin,
        execution_mode,
        verification: scan.verification,
        persistent_state,
    })
}

fn ended_verification(record: &Json) -> Option<Json> {
    record
        .get("payload")
        .and_then(|payload| payload.get("verification"))
        .filter(|value| !matches!(value, Json::Null))
        .cloned()
}

fn persistent_state(start: Option<&Json>, steps: u32) -> Option<Json> {
    let start = start?;
    if matches!(start, Json::Null) {
        return None;
    }
    let Json::Object(mut entries) = start.clone() else {
        return None;
    };
    if let Some((_, value)) = entries.iter_mut().find(|(key, _)| key == "steps") {
        *value = Json::from(steps);
    } else {
        entries.push(("steps".to_string(), Json::from(steps)));
    }
    Some(Json::Object(entries))
}

fn pending_approval_id(scan: &RunScan) -> Option<String> {
    scan.requested
        .iter()
        .rev()
        .find(|(_, approval_id)| {
            !scan.decided.contains(approval_id) && !scan.resolved.contains(approval_id)
        })
        .map(|(_, approval_id)| approval_id.clone())
}

fn run_state(
    scan: &RunScan,
    session_id: Option<&str>,
) -> (&'static str, bool, Option<String>, Option<String>) {
    if let Some((stop_reason, source, ended_at)) = &scan.ended {
        return (
            terminal_state(stop_reason, source),
            true,
            Some(stop_reason.clone()),
            Some(ended_at.clone()),
        );
    }
    let state = if pending_approval_id(scan).is_some() {
        "waiting_approval"
    } else if session_id.is_some() {
        "running"
    } else {
        "starting"
    };
    (state, false, None, None)
}

pub(super) fn terminal_state(stop_reason: &str, source_ref: &str) -> &'static str {
    match (stop_reason, source_ref) {
        ("error", "supervisor:interrupted") => "interrupted",
        ("end_turn", _) => "completed",
        ("cancelled", _) => "cancelled",
        _ => "failed",
    }
}

pub(super) fn string_field(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

fn unmapped_json(record: &Json) -> Json {
    Json::object(vec![
        (
            "seq",
            record.get("store_seq").cloned().unwrap_or(Json::Null),
        ),
        (
            "source",
            Json::string(record.get("source").and_then(Json::as_str).unwrap_or("")),
        ),
        (
            "reason",
            Json::string(record.get("reason").and_then(Json::as_str).unwrap_or("")),
        ),
        ("raw", record.get("raw").cloned().unwrap_or(Json::Null)),
    ])
}
