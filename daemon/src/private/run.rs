use crate::json::Json;
use crate::store::{RunDetail, RunView, SCHEMA_VERSION, Total};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateState {
    Running,
    Completed,
    Cancelled,
    Failed,
    Interrupted,
}

impl PrivateState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn terminal(self) -> bool {
        !matches!(self, Self::Running)
    }
}

#[derive(Clone, Debug)]
pub struct PrivateRun {
    pub run_id: String,
    pub session_id: Option<String>,
    pub bot_id: String,
    pub provider_id: String,
    pub provider_name: String,
    pub model: String,
    pub local: bool,
    pub prompt: Option<String>,
    pub state: PrivateState,
    pub stop_reason: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub events: Vec<(u64, Json)>,
    pub next_event: u64,
}

pub fn view(run: &PrivateRun, total: Total, pending: Option<String>) -> RunView {
    let waiting = pending.is_some() && run.state == PrivateState::Running;
    let state = if waiting {
        "waiting_approval"
    } else {
        run.state.as_str()
    };
    let cursor = run.next_event.saturating_sub(1).min(u64::from(u32::MAX)) as u32;
    RunView {
        run_id: run.run_id.clone(),
        session_id: run.session_id.clone(),
        bot_id: run.bot_id.clone(),
        backend: "zeroclaw".to_string(),
        prompt: run.prompt.clone().unwrap_or_default(),
        model: Some(run.model.clone()),
        provider: Some(run.provider_id.clone()),
        state,
        terminal: run.state.terminal(),
        created_at: run.started_at.clone(),
        started_at: Some(run.started_at.clone()),
        ended_at: run.ended_at.clone(),
        stop_reason: run.stop_reason.clone(),
        pending_approval_id: pending,
        event_cursor: cursor,
        cost: total,
        origin: None,
        execution_mode: "standard".to_string(),
        verification: None,
        persistent_state: None,
    }
}

pub fn detail(run: &PrivateRun, total: Total, pending: Option<String>) -> RunDetail {
    let unmapped = run
        .events
        .iter()
        .map(|(seq, record)| unmapped_entry(*seq, record))
        .collect();
    let next_cursor = (run.next_event > 1)
        .then(|| run.next_event.saturating_sub(1).min(u64::from(u32::MAX)) as u32);
    RunDetail {
        run: view(run, total, pending),
        events: Vec::new(),
        unmapped,
        tool_calls: Vec::new(),
        next_cursor,
        context_accounting: None,
        run_cap_usd: None,
    }
}

pub fn event_record(run_id: &str, seq: u64, message: &Json) -> Json {
    Json::object(vec![
        ("schema_version", Json::string(SCHEMA_VERSION)),
        ("store_seq", Json::from(seq)),
        ("run_id", Json::string(run_id)),
        ("run_seq", Json::from(seq)),
        ("record_kind", Json::string("unmapped")),
        ("source", Json::string("acp")),
        ("reason", Json::string("private live event; never stored")),
        ("raw", message.clone()),
        ("mapped", Json::from(false)),
        ("recorded_at", Json::string(crate::time::now_rfc3339())),
    ])
}

fn unmapped_entry(seq: u64, record: &Json) -> Json {
    Json::object(vec![
        ("seq", Json::from(seq)),
        ("source", Json::string("acp")),
        ("reason", Json::string("private live event; never stored")),
        ("raw", record.get("raw").cloned().unwrap_or(Json::Null)),
    ])
}
