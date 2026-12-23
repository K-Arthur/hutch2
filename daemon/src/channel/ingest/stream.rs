//! Coalesces ACP streaming deltas into bounded C3 unmapped records.
//!
//! ZeroClaw emits one `agent_message_chunk` / `agent_thought_chunk` per token.
//! Persisting every delta as its own record multiplies store writes and fsync
//! pressure with token count, so deltas within a short window are merged into
//! one synthetic ACP update with the same shape clients already read. A delta
//! arriving after the window is written immediately, keeping live streaming
//! latency unchanged for slow token streams.

use std::time::{Duration, Instant};

use crate::json::Json;

use super::{Ingest, RunBuffer};

const CHUNK_COALESCE_WINDOW: Duration = Duration::from_millis(50);
const CHUNK_COALESCE_BYTES: usize = 8 * 1024;
const MESSAGE_REASON: &str = "agent_message_chunk streaming delta: reassembled into run.ended.content; no standalone C3 event type";
const THOUGHT_REASON: &str = "agent_thought_chunk reasoning delta: no C3 thought event type";

pub(super) struct PendingText {
    text: String,
    last_flush: Option<Instant>,
}

impl PendingText {
    pub(super) fn new() -> Self {
        Self {
            text: String::new(),
            last_flush: None,
        }
    }

    fn push(&mut self, text: &str) -> bool {
        self.text.push_str(text);
        let now = Instant::now();
        let due = self
            .last_flush
            .is_none_or(|last| now.duration_since(last) >= CHUNK_COALESCE_WINDOW)
            || self.text.len() >= CHUNK_COALESCE_BYTES;
        if due {
            self.last_flush = Some(now);
        }
        due
    }

    fn take(&mut self) -> String {
        std::mem::take(&mut self.text)
    }
}

pub(super) fn message_chunk(ingest: &Ingest, run: &mut RunBuffer, text: &str) {
    if run.pending_message.push(text) {
        flush_messages(ingest, run);
    }
}

pub(super) fn thought_chunk(ingest: &Ingest, run: &mut RunBuffer, text: &str) {
    if run.pending_thought.push(text) {
        flush_thoughts(ingest, run);
    }
}

pub(super) fn flush_messages(ingest: &Ingest, run: &mut RunBuffer) {
    let text = run.pending_message.take();
    if text.is_empty() {
        return;
    }
    let raw = chunk_message(&run.session_id, "agent_message_chunk", &text);
    ingest.unmapped(&run.run_id, MESSAGE_REASON, &raw);
}

pub(super) fn flush_thoughts(ingest: &Ingest, run: &mut RunBuffer) {
    let text = run.pending_thought.take();
    if text.is_empty() {
        return;
    }
    let raw = chunk_message(&run.session_id, "agent_thought_chunk", &text);
    ingest.unmapped(&run.run_id, THOUGHT_REASON, &raw);
}

pub(super) fn flush_all(ingest: &Ingest, run: &mut RunBuffer) {
    flush_messages(ingest, run);
    flush_thoughts(ingest, run);
}

fn chunk_message(session_id: &str, kind: &str, text: &str) -> Json {
    Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("method", Json::string("session/update")),
        (
            "params",
            Json::object(vec![
                ("sessionId", Json::string(session_id)),
                (
                    "update",
                    Json::object(vec![
                        ("sessionUpdate", Json::string(kind)),
                        (
                            "content",
                            Json::object(vec![
                                ("type", Json::string("text")),
                                ("text", Json::string(text)),
                            ]),
                        ),
                    ]),
                ),
            ]),
        ),
    ])
}
