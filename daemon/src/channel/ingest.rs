use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::json::{self, Json};
use crate::store::payload::{CostSummary, Receipt};
use crate::store::{Direction, EventType, RecordDraft, Source, SourceKind, Store, StoreError};
use crate::time::now_rfc3339;

mod approval;
mod tools;

pub(crate) struct Ingest {
    store: Arc<Store>,
    state: Mutex<IngestState>,
    counter: AtomicU64,
}

struct IngestState {
    runs: HashMap<String, RunBuffer>,
}

pub(crate) struct RunBuffer {
    pub run_id: String,
    pub session_id: String,
    pub chunks: Vec<String>,
    pub proposals: HashMap<String, Proposal>,
    pub approvals: Vec<ApprovalInfo>,
    pub ended: bool,
}

#[derive(Clone)]
pub(crate) struct Proposal {
    pub tool_call_id: String,
    pub tool_name: String,
    pub raw_input: Json,
    pub merged: bool,
    pub occurred_at: String,
    pub approval_id: Option<String>,
}

pub(crate) struct ApprovalInfo {
    pub approval_id: String,
    pub tool: String,
    pub consumed: bool,
}

impl Ingest {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            state: Mutex::new(IngestState {
                runs: HashMap::new(),
            }),
            counter: AtomicU64::new(1),
        }
    }

    pub fn register(&self, run_id: &str, session_id: &str) {
        self.lock().runs.insert(
            session_id.to_string(),
            RunBuffer {
                run_id: run_id.to_string(),
                session_id: session_id.to_string(),
                chunks: Vec::new(),
                proposals: HashMap::new(),
                approvals: Vec::new(),
                ended: false,
            },
        );
    }

    pub fn observe_line(&self, line: &str) {
        let Ok(message) = json::parse(line) else {
            return;
        };
        self.observe(&message);
    }

    fn observe(&self, message: &Json) {
        if let Some(method) = message.get("method").and_then(Json::as_str) {
            match method {
                "session/update" => self.update(message),
                "session/request_permission" => self.permission(message),
                _ => {}
            }
            return;
        }
        self.response(message);
    }

    fn update(&self, message: &Json) {
        let Some(params) = message.get("params") else {
            return;
        };
        let Some(session) = params.get("sessionId").and_then(Json::as_str) else {
            return;
        };
        let Some(update) = params.get("update") else {
            return;
        };
        let kind = update
            .get("sessionUpdate")
            .and_then(Json::as_str)
            .unwrap_or("");
        let mut state = self.lock();
        let Some(run) = state.runs.get_mut(session) else {
            return;
        };
        match kind {
            "agent_message_chunk" => {
                let text = update
                    .get("content")
                    .and_then(|content| content.get("text"))
                    .and_then(Json::as_str)
                    .unwrap_or("");
                run.chunks.push(text.to_string());
                self.unmapped(
                    &run.run_id,
                    "agent_message_chunk streaming delta: reassembled into run.ended.content; no standalone C3 event type",
                    message,
                );
            }
            "agent_thought_chunk" => self.unmapped(
                &run.run_id,
                "agent_thought_chunk reasoning delta: no C3 thought event type",
                message,
            ),
            "tool_call" => tools::tool_call(self, run, update, message),
            "tool_call_update" => tools::tool_update(self, run, update, message),
            other => {
                let reason = format!("session/update {other:?} has no C3 event type");
                self.unmapped(&run.run_id, &reason, message);
            }
        }
    }

    fn permission(&self, message: &Json) {
        let Some(params) = message.get("params") else {
            return;
        };
        let Some(session) = params.get("sessionId").and_then(Json::as_str) else {
            return;
        };
        let mut state = self.lock();
        let Some(run) = state.runs.get_mut(session) else {
            return;
        };
        approval::approval(self, run, message, params);
    }

    fn response(&self, message: &Json) {
        let Some(result) = message.get("result") else {
            return;
        };
        let Some(session) = result.get("sessionId").and_then(Json::as_str) else {
            return;
        };
        if result.get("stopReason").and_then(Json::as_str).is_none() {
            return;
        }
        let mut state = self.lock();
        let Some(run) = state.runs.get_mut(session) else {
            return;
        };
        if run.ended {
            return;
        }
        let joined = run.chunks.concat();
        let terminal = result.get("content").and_then(Json::as_str);
        let content = terminal.unwrap_or(joined.as_str()).to_string();
        let matches = terminal.is_none_or(|value| value == joined.as_str());
        let total = self
            .store
            .run(&run.run_id)
            .ok()
            .flatten()
            .map(|detail| detail.run.cost)
            .unwrap_or_default();
        let stop_reason = map_stop_reason(
            result
                .get("stopReason")
                .and_then(Json::as_str)
                .unwrap_or("error"),
        );
        let now = now_rfc3339();
        let payload = crate::store::payload::run_ended(
            stop_reason,
            &content,
            run.chunks.len() as u32,
            matches,
            &now,
            CostSummary::from_total(&total),
        );
        let draft = RecordDraft::new(
            EventType::RunEnded,
            &run.run_id,
            &now,
            self.source(),
            payload,
        )
        .with_session(session);
        if let Err(error) = self.store.append(draft) {
            eprintln!("hutch channel ingest: cannot store run.ended: {error}");
        }
        run.ended = true;
    }

    pub(crate) fn append(&self, draft: RecordDraft) -> Result<Json, StoreError> {
        self.store.append(draft)
    }

    pub(crate) fn unmapped(&self, run_id: &str, reason: &str, raw: &Json) {
        if let Err(error) = self
            .store
            .append_unmapped(run_id, "acp", reason, raw.clone())
        {
            eprintln!("hutch channel ingest: cannot store unmapped record: {error}");
        }
    }

    pub(crate) fn source(&self) -> Source {
        Source {
            kind: SourceKind::Acp,
            reference: "acp".to_string(),
            seq: Some(self.counter.fetch_add(1, Ordering::SeqCst)),
            direction: Some(Direction::In),
        }
    }

    pub(crate) fn receipt(
        &self,
        tool_call_id: &str,
        kind: &str,
        outcome: &str,
        approval_id: Option<String>,
        output: Option<String>,
        source_form: &str,
    ) -> Receipt {
        Receipt {
            receipt_id: format!("receipt-{tool_call_id}"),
            kind: kind.to_string(),
            tool_call_id: tool_call_id.to_string(),
            approval_id,
            outcome: outcome.to_string(),
            command: None,
            target: None,
            output,
            output_truncated: false,
            recorded_at: now_rfc3339(),
            source_form: source_form.to_string(),
        }
    }

    pub(crate) fn cost_so_far(&self, run_id: &str) -> crate::store::payload::Money {
        let Some(total) = self
            .store
            .run(run_id)
            .ok()
            .flatten()
            .map(|detail| detail.run.cost)
        else {
            return crate::store::payload::Money::unknown();
        };
        match total.spent_usd() {
            Some(amount) => crate::store::payload::Money::hutch(amount),
            None => crate::store::payload::Money::unknown(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, IngestState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

fn map_stop_reason(reason: &str) -> &'static str {
    match reason {
        "end_turn" => "end_turn",
        "cancelled" => "cancelled",
        "timeout" => "timeout",
        "budget_exhausted" => "budget_exhausted",
        "policy_denied" => "policy_denied",
        _ => "error",
    }
}
