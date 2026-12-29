use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::json::{self, Json};
use crate::store::payload::{CostSummary, Receipt};
use crate::store::{Direction, EventType, RecordDraft, Source, SourceKind, Store, StoreError};
use crate::time::now_rfc3339;

mod delegation;
mod stream;
mod tools;

pub(crate) struct Ingest {
    store: Arc<Store>,
    private: Arc<crate::private::PrivateRuns>,
    persistent: Arc<crate::persistent::PersistentRegistry>,
    scrubber: Arc<crate::scrub::SecretScrubber>,
    state: Mutex<IngestState>,
    voice: Mutex<Option<IngestVoiceObserver>>,
    counter: AtomicU64,
}

/// Daemon-internal listeners for voice turns: streamed assistant text and
/// run completion. The text stays in memory; it never adds a store record.
type TextListener = Arc<dyn Fn(&str, &str) + Send + Sync>;
type EndedListener = Arc<dyn Fn(&str) + Send + Sync>;

pub(crate) struct IngestVoiceObserver {
    pub text: TextListener,
    pub ended: EndedListener,
}

struct IngestState {
    runs: HashMap<String, RunBuffer>,
}

pub(crate) struct RunBuffer {
    pub run_id: String,
    pub session_id: String,
    pub private: bool,
    pub chunks: Vec<String>,
    pending_message: stream::PendingText,
    pending_thought: stream::PendingText,
    pub proposals: HashMap<String, Proposal>,
    pub consumed_approvals: HashSet<String>,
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

impl Ingest {
    pub fn new_with_private(
        store: Arc<Store>,
        private: Arc<crate::private::PrivateRuns>,
        persistent: Arc<crate::persistent::PersistentRegistry>,
        scrubber: Arc<crate::scrub::SecretScrubber>,
    ) -> Self {
        Self {
            store,
            private,
            persistent,
            scrubber,
            state: Mutex::new(IngestState {
                runs: HashMap::new(),
            }),
            voice: Mutex::new(None),
            counter: AtomicU64::new(1),
        }
    }

    pub fn set_voice_observer(&self, observer: Option<IngestVoiceObserver>) {
        let mut guard = match self.voice.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = observer;
    }

    fn notify_text(&self, run_id: &str, text: &str) {
        let observer = match self.voice.lock() {
            Ok(guard) => guard.as_ref().map(|observer| Arc::clone(&observer.text)),
            Err(_) => None,
        };
        if let Some(listener) = observer {
            listener(run_id, text);
        }
    }

    fn notify_ended(&self, run_id: &str) {
        let observer = match self.voice.lock() {
            Ok(guard) => guard.as_ref().map(|observer| Arc::clone(&observer.ended)),
            Err(_) => None,
        };
        if let Some(listener) = observer {
            listener(run_id);
        }
    }

    pub fn register(&self, run_id: &str, session_id: &str) {
        self.lock().runs.insert(
            session_id.to_string(),
            RunBuffer {
                run_id: run_id.to_string(),
                session_id: session_id.to_string(),
                private: self.private.is_private(run_id),
                chunks: Vec::new(),
                pending_message: stream::PendingText::new(),
                pending_thought: stream::PendingText::new(),
                proposals: HashMap::new(),
                consumed_approvals: HashSet::new(),
                ended: false,
            },
        );
    }

    pub fn observe_line(&self, line: &str) {
        let Ok(mut message) = json::parse(line) else {
            return;
        };
        if crate::scrub::message_needs_scrub(&message) {
            message = self.scrubber.scrub_json(&message);
        }
        self.observe(&message);
    }

    fn observe(&self, message: &Json) {
        if let Some(method) = message.get("method").and_then(Json::as_str) {
            if method == "session/update" {
                self.update(message);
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
        if run.private {
            let run_id = run.run_id.clone();
            if kind == "agent_message_chunk" {
                let text = content_text(update).to_string();
                self.notify_text(&run_id, &text);
            }
            self.private.push_event(&run_id, message);
            return;
        }
        if kind != "agent_message_chunk" {
            stream::flush_messages(self, run);
        }
        if kind != "agent_thought_chunk" {
            stream::flush_thoughts(self, run);
        }
        match kind {
            "agent_message_chunk" => {
                let text = content_text(update);
                self.notify_text(&run.run_id, text);
                run.chunks.push(text.to_string());
                stream::message_chunk(self, run, text);
            }
            "agent_thought_chunk" => stream::thought_chunk(self, run, content_text(update)),
            "tool_call" => tools::tool_call(self, run, update, message),
            "tool_call_update" => tools::tool_update(self, run, update, message),
            other => {
                let reason = format!("session/update {other:?} has no C3 event type");
                self.unmapped(&run.run_id, &reason, message);
            }
        }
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
        let run_id = run.run_id.clone();
        if private_response(&self.private, run, result) {
            drop(state);
            self.notify_ended(&run_id);
            return;
        }
        stream::flush_all(self, run);
        if self.persistent.is_persistent(&run.run_id) {
            run.chunks.clear();
            drop(state);
            self.notify_ended(&run_id);
            return;
        }
        self.finish_normal(run, session, result);
        drop(state);
        self.notify_ended(&run_id);
    }

    fn finish_normal(&self, run: &mut RunBuffer, session: &str, result: &Json) {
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
        delegation::end_open(self, run, stop_reason);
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
        if draft
            .run_id
            .as_deref()
            .is_some_and(|run_id| self.private.is_private(run_id))
        {
            return Ok(Json::Null);
        }
        self.store.append(draft)
    }

    pub(crate) fn unmapped(&self, run_id: &str, reason: &str, raw: &Json) {
        if self.private.is_private(run_id) {
            self.private.push_event(run_id, raw);
            return;
        }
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

    pub(crate) fn store(&self) -> &Arc<Store> {
        &self.store
    }

    fn lock(&self) -> MutexGuard<'_, IngestState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

fn content_text(update: &Json) -> &str {
    update
        .get("content")
        .and_then(|content| content.get("text"))
        .and_then(Json::as_str)
        .unwrap_or("")
}

fn private_response(
    private: &crate::private::PrivateRuns,
    run: &mut RunBuffer,
    result: &Json,
) -> bool {
    if !run.private {
        return false;
    }
    let run_id = run.run_id.clone();
    let stop_reason = result
        .get("stopReason")
        .and_then(Json::as_str)
        .unwrap_or("error");
    private.finish_from_stop(&run_id, stop_reason);
    run.ended = true;
    true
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
