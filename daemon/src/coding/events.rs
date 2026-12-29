//! Maps ACP `session/update` notifications onto C3 transcript events.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::store::payload::{self, ToolProposed};
use crate::store::{Direction, EventType, RecordDraft, Source, SourceKind, Store};

use super::events_util::{
    ToolProposal, content_text, has_args, infer_tool_name, merge, object_or_empty,
    synthetic_cancelled, terminal,
};

const STREAM_FLUSH_BYTES: usize = 400;
const STREAM_FLUSH_INTERVAL: Duration = Duration::from_millis(120);

pub struct TurnEvents {
    pub(super) run_id: String,
    engine: String,
    session_id: String,
    pub(super) store: Arc<Store>,
    pub chunks: Vec<String>,
    pub chunk_count: u32,
    stream: String,
    last_flush: Instant,
    proposals: HashMap<String, ToolProposal>,
    pub usage: Option<Json>,
}

impl TurnEvents {
    pub fn new(run_id: &str, engine: &str, session_id: &str, store: Arc<Store>) -> Self {
        Self {
            run_id: run_id.to_string(),
            engine: engine.to_string(),
            session_id: session_id.to_string(),
            store,
            chunks: Vec::new(),
            chunk_count: 0,
            stream: String::new(),
            last_flush: Instant::now(),
            proposals: HashMap::new(),
            usage: None,
        }
    }

    pub(super) fn message_chunk(&mut self, update: &Json) {
        let text = content_text(update);
        if text.is_empty() {
            return;
        }
        self.chunks.push(text.clone());
        self.chunk_count += 1;
        self.stream.push_str(&text);
        self.maybe_flush(false);
    }

    pub(super) fn tool_call(&mut self, update: &Json) {
        let Some(id) = update.get("toolCallId").and_then(Json::as_str) else {
            return;
        };
        if self.proposals.contains_key(id) || synthetic_cancelled(update) {
            return;
        }
        let raw_input = object_or_empty(update.get("rawInput"));
        let name = infer_tool_name(update);
        let mut proposal = ToolProposal {
            id: id.to_string(),
            name,
            raw_input,
            occurred_at: crate::time::now_rfc3339(),
            proposed: false,
            executed: false,
        };
        if has_args(&proposal.raw_input) {
            self.emit_proposed(&mut proposal, Some("tool_call"));
        }
        self.proposals.insert(id.to_string(), proposal);
    }

    pub(super) fn tool_update(&mut self, update: &Json) {
        let Some(id) = update
            .get("toolCallId")
            .and_then(Json::as_str)
            .map(str::to_string)
        else {
            return;
        };
        if synthetic_cancelled(update) || id.starts_with("turn-cancelled-") {
            return;
        }
        let status = update
            .get("status")
            .and_then(Json::as_str)
            .unwrap_or("running");
        if !self.proposals.contains_key(&id) {
            let name = infer_tool_name(update);
            let proposal = ToolProposal {
                id: id.clone(),
                name,
                raw_input: object_or_empty(update.get("rawInput")),
                occurred_at: crate::time::now_rfc3339(),
                proposed: false,
                executed: false,
            };
            self.proposals.insert(id.clone(), proposal);
        }
        let Some(mut proposal) = self.proposals.remove(&id) else {
            return;
        };
        let incoming = update.get("rawInput");
        let had_args = has_args(&proposal.raw_input);
        if let Some(incoming) = incoming.filter(|value| value.as_object().is_some()) {
            proposal.raw_input = merge(proposal.raw_input.clone(), incoming);
        }
        if let Some(name) = update.get("name").and_then(Json::as_str) {
            proposal.name = name.to_string();
        }
        if !proposal.proposed
            && (has_args(&proposal.raw_input) || !matches!(status, "running" | "in_progress"))
        {
            let source = if had_args {
                "tool_call+tool_call_update"
            } else {
                "tool_call_update"
            };
            self.emit_proposed(&mut proposal, Some(source));
        }
        if terminal(status) && !proposal.executed {
            super::events_util::emit_executed(self, &mut proposal, update, status);
        }
        self.proposals.insert(id, proposal);
    }

    pub fn maybe_flush(&mut self, force: bool) {
        if self.stream.is_empty() {
            return;
        }
        let due = force
            || self.stream.len() >= STREAM_FLUSH_BYTES
            || self.last_flush.elapsed() >= STREAM_FLUSH_INTERVAL;
        if !due {
            return;
        }
        let text = std::mem::take(&mut self.stream);
        self.last_flush = Instant::now();
        self.append_unmapped(
            "assistant message delta",
            Json::object(vec![
                ("event", Json::string("assistant_delta")),
                ("text", Json::string(text)),
            ]),
        );
    }

    pub fn finish_proposals(&mut self) {
        let ids: Vec<String> = self
            .proposals
            .iter()
            .filter(|(_, proposal)| !proposal.proposed)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Some(mut proposal) = self.proposals.remove(&id) {
                self.emit_proposed(&mut proposal, None);
                self.proposals.insert(id, proposal);
            }
        }
    }

    pub fn content(&self) -> String {
        self.chunks.concat()
    }

    fn emit_proposed(&mut self, proposal: &mut ToolProposal, args_source: Option<&str>) {
        let payload = payload::tool_proposed(&ToolProposed {
            tool_call_id: &proposal.id,
            tool_name: &proposal.name,
            raw_input: proposal.raw_input.clone(),
            status: "pending",
            approval_id: None,
            proposed_at: &proposal.occurred_at,
        });
        let payload = payload::tool_proposed_with_args(payload, args_source, None);
        self.append_event(
            EventType::ToolProposed,
            payload,
            &proposal.occurred_at.clone(),
        );
        proposal.proposed = true;
    }

    pub(super) fn append_event(&self, event_type: EventType, payload: Json, occurred_at: &str) {
        let source = Source {
            kind: SourceKind::Acp,
            reference: self.engine.clone(),
            seq: None,
            direction: Some(Direction::In),
        };
        let draft = RecordDraft::new(event_type, &self.run_id, occurred_at, source, payload)
            .with_session(&self.session_id);
        if let Err(error) = self.store.append(draft) {
            eprintln!("hutch coding: cannot store coding event: {error}");
        }
    }
}
