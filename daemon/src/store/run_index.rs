//! Maintained run views for the runs list. `Store::open` folds existing
//! records once and every append updates only its own run, so listing runs
//! costs what the answer costs rather than re-scanning the whole transcript
//! per run.

use std::collections::{HashMap, HashSet};

use crate::json::Json;

use super::cost::Total;
use super::projections;
use super::read::{self, RunView};
use super::rollup::add_cost;

#[derive(Default)]
pub(super) struct RunIndex {
    summaries: HashMap<String, RunSummary>,
    order: Vec<(String, usize)>,
}

impl RunIndex {
    pub(super) fn observe(&mut self, record: &Json) {
        let Some(run_id) = record.get("run_id").and_then(Json::as_str) else {
            return;
        };
        let is_start = record.get("type").and_then(Json::as_str) == Some("run.started");
        let start = is_start.then(|| StartInfo::from_record(record)).flatten();
        let summary = self.summaries.entry(run_id.to_string()).or_default();
        summary.observe(record);
        if let Some(start) = start {
            let start_index = summary.starts.len();
            summary.starts.push(start);
            self.order.push((run_id.to_string(), start_index));
        }
    }

    pub(super) fn page(&self, state: Option<&str>, limit: Option<usize>) -> Vec<RunView> {
        let mut runs = Vec::new();
        for (run_id, start_index) in self.order.iter().rev() {
            let Some(summary) = self.summaries.get(run_id) else {
                continue;
            };
            let Some(start) = summary.starts.get(*start_index) else {
                continue;
            };
            let view = summary.view(run_id, start);
            if state.is_some_and(|wanted| view.state != wanted) {
                continue;
            }
            runs.push(view);
            if limit.is_some_and(|limit| runs.len() >= limit) {
                break;
            }
        }
        runs
    }
}

struct StartInfo {
    session_id: Option<String>,
    created_at: String,
    bot_id: String,
    backend: String,
    prompt: String,
    model: String,
    provider: String,
    source_ref: Option<String>,
    execution_mode: String,
    persistent: Option<Json>,
}

impl StartInfo {
    fn from_record(record: &Json) -> Option<Self> {
        let payload = record.get("payload")?;
        Some(Self {
            session_id: record
                .get("session_id")
                .and_then(Json::as_str)
                .map(str::to_string),
            created_at: record
                .get("occurred_at")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string(),
            bot_id: read::string_field(payload, "bot_id"),
            backend: read::string_field(payload, "backend"),
            prompt: read::string_field(payload, "prompt"),
            model: read::string_field(payload, "model"),
            provider: read::string_field(payload, "provider"),
            source_ref: record
                .get("source")
                .and_then(|source| source.get("ref"))
                .and_then(Json::as_str)
                .map(str::to_string),
            execution_mode: payload
                .get("execution_mode")
                .and_then(Json::as_str)
                .unwrap_or("standard")
                .to_string(),
            persistent: payload.get("persistent").cloned(),
        })
    }
}

#[derive(Default)]
struct RunSummary {
    starts: Vec<StartInfo>,
    event_cursor: u32,
    requested: Vec<(u32, String)>,
    decided: HashSet<String>,
    resolved: HashSet<String>,
    ended: Option<(String, String, String)>,
    verification: Option<Json>,
    persistent_steps: u32,
    cost: Total,
    job_chat_id: Option<String>,
}

impl RunSummary {
    fn observe(&mut self, record: &Json) {
        let run_seq = record.get("run_seq").and_then(Json::as_u32).unwrap_or(0);
        self.event_cursor = self.event_cursor.max(run_seq);
        self.observe_channel(record);
        match record.get("type").and_then(Json::as_str) {
            Some("approval.requested") => self.observe_requested(record, run_seq),
            Some("approval.decided") => {
                if let Some(id) = read::payload_field(record, "approval_id") {
                    self.decided.insert(id.to_string());
                }
            }
            Some("approval.expired") | Some("approval.withdrawn") => {
                if let Some(id) = read::payload_field(record, "approval_id") {
                    self.resolved.insert(id.to_string());
                }
            }
            Some("run.ended") => self.observe_ended(record),
            Some("persistent.step") => {
                self.persistent_steps = self.persistent_steps.saturating_add(1);
            }
            Some("budget.tick") => {
                if let Some(cost) = record
                    .get("payload")
                    .and_then(|payload| payload.get("cost"))
                {
                    self.cost = add_cost(self.cost, cost);
                }
            }
            _ => read::legacy_resolution(record, &mut self.resolved),
        }
    }

    fn observe_requested(&mut self, record: &Json, run_seq: u32) {
        if let Some(id) = read::payload_field(record, "approval_id")
            && !read::is_proposal_request(record)
        {
            self.requested.push((run_seq, id.to_string()));
        }
    }

    fn observe_ended(&mut self, record: &Json) {
        let stop_reason = read::payload_field(record, "stop_reason").unwrap_or("error");
        let source = record
            .get("source")
            .and_then(|source| source.get("ref"))
            .and_then(Json::as_str)
            .unwrap_or("");
        let ended_at = read::payload_field(record, "ended_at").unwrap_or("");
        self.verification = record
            .get("payload")
            .and_then(|payload| payload.get("verification"))
            .filter(|value| !matches!(value, Json::Null))
            .cloned();
        self.ended = Some((
            stop_reason.to_string(),
            source.to_string(),
            ended_at.to_string(),
        ));
    }

    fn observe_channel(&mut self, record: &Json) {
        if self.job_chat_id.is_some() {
            return;
        }
        self.job_chat_id = projections::channel_chat_id(record);
    }

    fn pending_approval_id(&self) -> Option<String> {
        self.requested
            .iter()
            .rev()
            .find(|(_, id)| !self.decided.contains(id) && !self.resolved.contains(id))
            .map(|(_, id)| id.clone())
    }

    fn view(&self, run_id: &str, start: &StartInfo) -> RunView {
        let pending = self.pending_approval_id();
        let (state, terminal, stop_reason, ended_at) = run_state(self, start, pending.is_some());
        let origin = start.source_ref.as_deref().and_then(|reference| {
            projections::run_origin_value(reference, self.job_chat_id.clone())
        });
        let persistent_state = start.persistent.as_ref().and_then(|value| {
            if matches!(value, Json::Null) {
                return None;
            }
            let Json::Object(mut entries) = value.clone() else {
                return None;
            };
            entries.push(("steps".to_string(), Json::from(self.persistent_steps)));
            Some(Json::Object(entries))
        });
        RunView {
            run_id: run_id.to_string(),
            session_id: start.session_id.clone(),
            bot_id: start.bot_id.clone(),
            backend: start.backend.clone(),
            prompt: start.prompt.clone(),
            model: Some(start.model.clone()),
            provider: Some(start.provider.clone()),
            state,
            terminal,
            created_at: start.created_at.clone(),
            started_at: start.session_id.as_ref().map(|_| start.created_at.clone()),
            ended_at,
            stop_reason,
            pending_approval_id: pending,
            event_cursor: self.event_cursor,
            cost: self.cost,
            origin,
            execution_mode: start.execution_mode.clone(),
            verification: self.verification.clone(),
            persistent_state,
        }
    }
}

fn run_state(
    summary: &RunSummary,
    start: &StartInfo,
    pending: bool,
) -> (&'static str, bool, Option<String>, Option<String>) {
    if let Some((stop_reason, source, ended_at)) = &summary.ended {
        return (
            read::terminal_state(stop_reason, source),
            true,
            Some(stop_reason.clone()),
            Some(ended_at.clone()),
        );
    }
    let state = if pending {
        "waiting_approval"
    } else if start.session_id.is_some() {
        "running"
    } else {
        "starting"
    };
    (state, false, None, None)
}
