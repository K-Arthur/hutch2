use crate::json::Json;
use crate::store::{Direction, EventType, payload};
use crate::supervisor::coding::CodingError;
use crate::supervisor::coding::protocol::{self, Incoming};
use crate::supervisor::coding::trace::proposals;
use crate::time::now_rfc3339;

use super::{Entry, TraceAction, TraceRecorder, error_message, prompt_outcome};

#[derive(Clone, Debug)]
pub struct PromptOutcome {
    pub stop_reason: String,
    pub content: String,
    pub matches: bool,
    pub chunk_count: u32,
    pub occurred_at: String,
    pub trace_seq: u64,
}

fn chunk_reason() -> &'static str {
    "agent_message_chunk streaming delta: reassembled into run.ended.content; no standalone C3 event type"
}

fn fixed_update_reason(kind: &str) -> Option<&'static str> {
    match kind {
        "agent_thought_chunk" => {
            Some("agent_thought_chunk reasoning delta: no C3 thought event type")
        }
        "available_commands_update" => {
            Some("available_commands_update capability advertisement; no C3 event type")
        }
        "usage_update" => Some(
            "usage_update context meter; provider calls are costed through the ACP proxy and this is not a cost tick",
        ),
        _ => None,
    }
}

impl TraceRecorder {
    pub fn record_outbound_request(
        &mut self,
        id: u64,
        method: &str,
        value: &Json,
    ) -> Result<u64, CodingError> {
        let seq = self.record_trace(Direction::Out, value)?;
        let occurred_at = now_rfc3339();
        if method == "session/prompt" && !self.started {
            self.pending_methods.insert(id, method.to_string());
            let payload = payload::run_started(&payload::RunStarted {
                prompt: self.metadata.prompt.clone(),
                bot_id: self.metadata.bot_id.clone(),
                backend: "opencode".to_string(),
                provider: self.metadata.provider.clone(),
                model: self.metadata.model.clone(),
                routing_chain: self.metadata.routing_chain.clone(),
                routing_index: self.metadata.routing_index,
                routing_variant: None,
                request_id: format!("req-{}", self.metadata.run_id),
                turn: self.metadata.turn,
            });
            self.queue.insert(
                seq,
                Entry::Event {
                    event_type: EventType::RunStarted,
                    payload,
                    occurred_at,
                    direction: Direction::Out,
                },
            );
            self.started = true;
        } else if method == "session/prompt" {
            self.pending_methods
                .insert(id, "session/prompt.followup".to_string());
            self.chunks.clear();
            self.queue.insert(
                seq,
                Entry::Unmapped {
                    raw: value.clone(),
                    reason:
                        "session/prompt follow-up: fix attempt or self-review; no C3 event type"
                            .to_string(),
                },
            );
        } else {
            self.pending_methods.insert(id, method.to_string());
            self.queue.insert(
                seq,
                Entry::Unmapped {
                    raw: value.clone(),
                    reason: protocol::describe_outbound_request(method),
                },
            );
        }
        self.flush();
        Ok(seq)
    }

    pub fn record_outbound_response(
        &mut self,
        value: &Json,
        reason: &str,
    ) -> Result<u64, CodingError> {
        let seq = self.record_trace(Direction::Out, value)?;
        self.queue.insert(
            seq,
            Entry::Unmapped {
                raw: value.clone(),
                reason: reason.to_string(),
            },
        );
        self.flush();
        Ok(seq)
    }

    pub fn record_inbound(&mut self, line: &str) -> Result<Vec<TraceAction>, CodingError> {
        let (value, _) = match protocol::parse_incoming(line) {
            Ok(pair) => pair,
            Err(error) => {
                let wrapped = Json::object(vec![("unparseable_acp_line", Json::string(line))]);
                let wrapped = self.scrubber.scrub_json(&wrapped);
                let seq = self.record_trace(Direction::In, &wrapped)?;
                self.queue.insert(
                    seq,
                    Entry::Unmapped {
                        raw: wrapped,
                        reason: format!("malformed ACP line: {error}"),
                    },
                );
                self.flush();
                return Ok(Vec::new());
            }
        };
        let value = self.scrubber.scrub_message(&value);
        let (_, incoming) = protocol::parse_incoming(&value.to_string()).map_err(|error| {
            CodingError::new(
                "backend_error",
                format!("cannot re-read scrubbed ACP message: {error}"),
            )
        })?;
        let seq = self.record_trace(Direction::In, &value)?;
        self.map_incoming(seq, value, incoming)
    }

    fn map_incoming(
        &mut self,
        seq: u64,
        value: Json,
        incoming: Incoming,
    ) -> Result<Vec<TraceAction>, CodingError> {
        match incoming {
            Incoming::Response { id, result, error } => {
                Ok(self.map_response(seq, value, id, result, error))
            }
            Incoming::Request { id, method, params } => {
                Ok(self.map_request(seq, value, id, method, params))
            }
            Incoming::Notification { method, params } => {
                if method == "session/update" {
                    Ok(self.map_update(seq, value, &params))
                } else {
                    self.push_unmapped(
                        seq,
                        value,
                        format!("notification {method}: no C3 event type"),
                        Direction::In,
                    );
                    self.flush();
                    Ok(Vec::new())
                }
            }
            Incoming::Other => {
                self.push_unmapped(
                    seq,
                    value,
                    "unrecognized ACP message: no C3 event type",
                    Direction::In,
                );
                self.flush();
                Ok(Vec::new())
            }
        }
    }

    fn map_response(
        &mut self,
        seq: u64,
        value: Json,
        id: Json,
        result: Option<Json>,
        error: Option<Json>,
    ) -> Vec<TraceAction> {
        let Some(number) = id.as_u64() else {
            self.push_unmapped(
                seq,
                value,
                "ACP response with a non-numeric id",
                Direction::In,
            );
            self.flush();
            return Vec::new();
        };
        let method = self
            .pending_methods
            .remove(&number)
            .unwrap_or_else(|| "unknown".to_string());
        if method == "session/prompt" {
            let outcome = prompt_outcome(seq, &self.chunks, result.as_ref(), error.as_ref());
            self.queue.insert(seq, Entry::PendingPrompt);
            return vec![TraceAction::PromptResult(outcome)];
        }
        if method == "session/prompt.followup" {
            let outcome = prompt_outcome(seq, &self.chunks, result.as_ref(), error.as_ref());
            self.push_unmapped(
                seq,
                value,
                "session/prompt follow-up response: fix attempt or self-review; no C3 event type",
                Direction::In,
            );
            self.flush();
            return vec![TraceAction::PromptResult(outcome)];
        }
        let mapped_result = match (&result, &error) {
            (_, Some(error)) => Err(error_message(error)),
            (Some(result), None) => Ok(result.clone()),
            (None, None) => Ok(Json::Null),
        };
        self.push_unmapped(
            seq,
            value,
            protocol::describe_inbound_response(&method),
            Direction::In,
        );
        self.flush();
        vec![TraceAction::Response {
            id: number,
            result: mapped_result,
        }]
    }

    fn map_request(
        &mut self,
        seq: u64,
        value: Json,
        id: Json,
        method: String,
        params: Json,
    ) -> Vec<TraceAction> {
        if method == "session/request_permission" {
            self.push_unmapped(
                seq,
                value,
                "session/request_permission: permission handled by coding confinement; policy decisions recorded separately",
                Direction::In,
            );
            self.flush();
            return vec![TraceAction::Permission { id, params }];
        }
        self.push_unmapped(
            seq,
            value,
            format!("unsupported client request {method}"),
            Direction::In,
        );
        self.flush();
        vec![TraceAction::Unsupported { id, method }]
    }

    fn map_update(&mut self, seq: u64, value: Json, params: &Json) -> Vec<TraceAction> {
        let Some(update) = params.get("update") else {
            self.push_unmapped(
                seq,
                value,
                "session/update without update object",
                Direction::In,
            );
            return self.flush_update(None);
        };
        let kind = update
            .get("sessionUpdate")
            .and_then(Json::as_str)
            .unwrap_or("");
        let action = match kind {
            "agent_message_chunk" => {
                let text = update
                    .get("content")
                    .and_then(|content| content.get("text"))
                    .and_then(Json::as_str)
                    .unwrap_or("");
                self.append_chunk(text);
                self.push_unmapped(seq, value, chunk_reason(), Direction::In);
                None
            }
            "tool_call" => proposals::map_tool_call(self, seq, update, value),
            "tool_call_update" => proposals::map_tool_update(self, seq, update, value),
            other => {
                let reason = fixed_update_reason(other)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("session/update {other:?} has no C3 event type"));
                self.push_unmapped(seq, value, reason, Direction::In);
                None
            }
        };
        self.flush_update(action)
    }

    fn flush_update(&mut self, action: Option<TraceAction>) -> Vec<TraceAction> {
        self.flush();
        action.into_iter().collect()
    }

    pub fn emit_run_ended(
        &mut self,
        outcome: &PromptOutcome,
        stop_reason: &str,
        content: &str,
        matches: bool,
        summary: payload::CostSummary,
    ) {
        self.resolve_open_proposals();
        let payload = payload::run_ended(
            stop_reason,
            content,
            outcome.chunk_count,
            matches,
            &outcome.occurred_at,
            summary,
        );
        let ended = Entry::Event {
            event_type: EventType::RunEnded,
            payload,
            occurred_at: outcome.occurred_at.clone(),
            direction: Direction::In,
        };
        // The run's terminal record must land after every trace line it
        // accounts for, including gate follow-up prompts that arrived after
        // the initial prompt response and share its queue order.
        let pending: Vec<(u64, Entry)> = std::mem::take(&mut self.queue).into_iter().collect();
        for (seq, entry) in pending {
            if seq != outcome.trace_seq {
                self.emit_entry(seq, entry);
            }
        }
        self.emit_entry(outcome.trace_seq, ended);
        self.emit_cursor = self.seq + 1;
    }

    pub fn resolve_open_proposals(&mut self) {
        let open: Vec<(String, u64)> = self
            .proposals
            .iter()
            .filter(|(_, proposal)| !proposal.merged)
            .map(|(id, proposal)| (id.clone(), proposal.seq))
            .collect();
        for (id, seq) in open {
            if let Some(proposal) = self.proposals.get_mut(&id) {
                let payload = proposals::proposed_payload(proposal, None, None);
                let occurred = proposal.occurred_at.clone();
                self.queue.insert(
                    seq,
                    Entry::Event {
                        event_type: EventType::ToolProposed,
                        payload,
                        occurred_at: occurred,
                        direction: Direction::In,
                    },
                );
                proposal.merged = true;
            }
        }
    }
}
