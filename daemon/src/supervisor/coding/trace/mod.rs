mod map;
mod proposals;

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use crate::json::Json;
use crate::store::{Direction, EventType, RecordDraft, Source, SourceKind, Store, payload};
use crate::supervisor::coding::CodingError;
use crate::time::now_rfc3339;

use proposals::ProposalState;

pub use map::PromptOutcome;
pub use proposals::map_stop_reason;

#[derive(Clone, Debug)]
pub struct TraceMetadata {
    pub run_id: String,
    pub bot_id: String,
    pub prompt: String,
    pub provider: String,
    pub model: String,
    pub routing_chain: Vec<String>,
    pub routing_index: u32,
    pub turn: u32,
}

#[derive(Clone, Debug)]
pub enum TraceAction {
    Response {
        id: u64,
        result: Result<Json, String>,
    },
    Permission {
        id: Json,
        params: Json,
    },
    Unsupported {
        id: Json,
        method: String,
    },
    PromptResult(PromptOutcome),
    ToolActivity {
        tool: String,
        raw_input: Json,
    },
}

pub(super) enum Entry {
    Unmapped {
        raw: Json,
        reason: String,
    },
    Event {
        event_type: EventType,
        payload: Json,
        occurred_at: String,
        direction: Direction,
    },
    PendingTool,
    PendingPrompt,
}

pub struct TraceRecorder {
    pub(super) store: Arc<Store>,
    pub(super) metadata: TraceMetadata,
    trace_file: File,
    scrubber: Arc<crate::scrub::SecretScrubber>,
    pub(super) seq: u64,
    emit_cursor: u64,
    pub(super) started: bool,
    pub(super) session_id: Option<String>,
    pub(super) pending_methods: HashMap<u64, String>,
    pub(super) chunks: Vec<String>,
    pub(super) proposals: HashMap<String, ProposalState>,
    pub(super) queue: BTreeMap<u64, Entry>,
}

impl TraceRecorder {
    pub fn new(
        store: Arc<Store>,
        metadata: TraceMetadata,
        trace_path: &Path,
        scrubber: Arc<crate::scrub::SecretScrubber>,
    ) -> Result<Self, CodingError> {
        let trace_file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(trace_path)
            .map_err(|error| {
                CodingError::new(
                    "backend_error",
                    format!("cannot open ACP trace {}: {error}", trace_path.display()),
                )
            })?;
        Ok(Self {
            store,
            metadata,
            trace_file,
            scrubber,
            seq: 0,
            emit_cursor: 1,
            started: false,
            session_id: None,
            pending_methods: HashMap::new(),
            chunks: Vec::new(),
            proposals: HashMap::new(),
            queue: BTreeMap::new(),
        })
    }

    pub fn set_session_id(&mut self, session_id: &str) {
        self.session_id = Some(session_id.to_string());
    }

    pub(super) fn push_unmapped(
        &mut self,
        seq: u64,
        raw: Json,
        reason: impl Into<String>,
        _direction: Direction,
    ) {
        self.queue.insert(
            seq,
            Entry::Unmapped {
                raw,
                reason: reason.into(),
            },
        );
    }

    pub(super) fn push_event(
        &mut self,
        seq: u64,
        event_type: EventType,
        payload: Json,
        occurred_at: String,
        direction: Direction,
    ) {
        self.queue.insert(
            seq,
            Entry::Event {
                event_type,
                payload,
                occurred_at,
                direction,
            },
        );
    }

    pub(super) fn insert_proposal(&mut self, tool_call_id: String, proposal: ProposalState) {
        self.proposals.insert(tool_call_id, proposal);
    }

    pub(super) fn push_pending_tool(&mut self, seq: u64) {
        self.queue.insert(seq, Entry::PendingTool);
    }

    pub(super) fn replace_proposal(&mut self, id: &str, proposal: ProposalState) {
        self.proposals.insert(id.to_string(), proposal);
    }

    pub(super) fn proposal(&self, id: &str) -> Option<&ProposalState> {
        self.proposals.get(id)
    }

    pub(super) fn append_chunk(&mut self, text: &str) {
        self.chunks.push(text.to_string());
    }

    pub fn flush_ready(&mut self) {
        self.resolve_open_proposals();
        self.flush();
    }

    pub(super) fn flush(&mut self) {
        if !self.started {
            return;
        }
        while let Some(entry) = self.queue.get(&self.emit_cursor) {
            if matches!(entry, Entry::PendingTool | Entry::PendingPrompt) {
                break;
            }
            let seq = self.emit_cursor;
            let entry = self.queue.remove(&seq).expect("entry exists");
            self.emit_entry(seq, entry);
            self.emit_cursor += 1;
        }
    }

    fn emit_entry(&self, seq: u64, entry: Entry) {
        match entry {
            Entry::Unmapped { raw, reason } => {
                let reason = format!("acp trace seq {seq}: {reason}");
                if let Err(error) =
                    self.store
                        .append_unmapped(&self.metadata.run_id, "acp", &reason, raw)
                {
                    eprintln!("hutch coding: cannot store unmapped ACP record: {error}");
                }
            }
            Entry::Event {
                event_type,
                payload,
                occurred_at,
                direction,
            } => {
                let source = Source {
                    kind: SourceKind::Acp,
                    reference: "opencode".to_string(),
                    seq: Some(seq),
                    direction: Some(direction),
                };
                let mut draft = RecordDraft::new(
                    event_type,
                    &self.metadata.run_id,
                    occurred_at,
                    source,
                    payload,
                );
                if let Some(session) = &self.session_id {
                    draft = draft.with_session(session);
                }
                if let Err(error) = self.store.append(draft) {
                    eprintln!("hutch coding: cannot store ACP event: {error}");
                }
            }
            Entry::PendingTool | Entry::PendingPrompt => {}
        }
    }

    pub(super) fn record_trace(
        &mut self,
        direction: Direction,
        value: &Json,
    ) -> Result<u64, CodingError> {
        self.seq += 1;
        let seq = self.seq;
        let direction_text = match direction {
            Direction::In => "in",
            Direction::Out => "out",
        };
        let entry = Json::object(vec![
            ("seq", Json::from(seq)),
            ("direction", Json::string(direction_text)),
            ("ts", Json::string(now_rfc3339())),
            ("message", value.clone()),
        ]);
        writeln!(self.trace_file, "{entry}")
            .and_then(|_| self.trace_file.flush())
            .map_err(|error| {
                CodingError::new("backend_error", format!("cannot write ACP trace: {error}"))
            })?;
        Ok(seq)
    }
}

pub(super) fn prompt_outcome(
    trace_seq: u64,
    chunks: &[String],
    result: Option<&Json>,
    error: Option<&Json>,
) -> PromptOutcome {
    let joined = chunks.concat();
    let occurred_at = now_rfc3339();
    if error.is_some() {
        return PromptOutcome {
            stop_reason: "error".to_string(),
            content: joined,
            matches: true,
            chunk_count: chunks.len() as u32,
            occurred_at,
            trace_seq,
        };
    }
    let result = result.unwrap_or(&Json::Null);
    let terminal = result.get("content").and_then(Json::as_str);
    let content = terminal.unwrap_or(joined.as_str()).to_string();
    let matches = terminal.is_none_or(|value| value == joined.as_str());
    let stop_reason = result
        .get("stopReason")
        .and_then(Json::as_str)
        .unwrap_or("error")
        .to_string();
    PromptOutcome {
        stop_reason,
        content,
        matches,
        chunk_count: chunks.len() as u32,
        occurred_at,
        trace_seq,
    }
}

pub(super) fn error_message(error: &Json) -> String {
    error
        .get("message")
        .and_then(Json::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| error.to_string())
}

pub(super) fn command_target(input: &Json) -> (Option<String>, Option<String>) {
    let command = input.get("command").and_then(Json::as_str);
    let url = input.get("url").and_then(Json::as_str);
    let path = path_field(input);
    let target = command.or(url).or(path.as_deref()).map(str::to_string);
    let command = command.or(url).map(str::to_string);
    (command, target)
}

pub(super) fn path_field(input: &Json) -> Option<String> {
    for key in ["path", "filePath", "file", "target", "file_path"] {
        if let Some(value) = input.get(key).and_then(Json::as_str)
            && !value.is_empty()
        {
            return Some(value.to_string());
        }
    }
    None
}

#[allow(unused_imports)]
use payload as _payload;
