use serde_json::Value;

use super::{
    Item, ItemKind, ItemKind::Approval, SystemKind, ToolState, ToolView, is_terminal_state,
};
use crate::model::ToolCallJoin;

pub(super) fn build_timeline(
    prompt: &str,
    records: &[Value],
    tool_calls: &[ToolCallJoin],
    run_state: &str,
    pending_approval: Option<&str>,
    created_at: &str,
) -> Vec<Item> {
    let terminal = is_terminal_state(run_state);
    let waiting = run_state == "waiting_approval" || (pending_approval.is_some() && !terminal);
    let mut builder = Builder::new(prompt, created_at, terminal, waiting);
    for record in records {
        builder.apply_record(record);
    }
    builder.apply_joins(tool_calls);
    builder.finish();
    builder.items
}

struct Builder {
    items: Vec<Item>,
    assistant: Option<usize>,
    ended_text: String,
    content_matches: bool,
    terminal: bool,
    waiting: bool,
}

impl Builder {
    fn new(prompt: &str, created_at: &str, terminal: bool, waiting: bool) -> Self {
        Self {
            items: vec![Item {
                kind: ItemKind::User(prompt.to_string()),
                time: short_time(created_at),
            }],
            assistant: None,
            ended_text: String::new(),
            content_matches: true,
            terminal,
            waiting,
        }
    }

    fn open_assistant(&mut self, time: Option<String>) -> usize {
        if let Some(index) = self.assistant {
            return index;
        }
        let index = self.items.len();
        self.items.push(Item {
            kind: ItemKind::Assistant(String::new()),
            time,
        });
        self.assistant = Some(index);
        index
    }

    fn close_assistant(&mut self) {
        self.assistant = None;
    }

    fn apply_record(&mut self, record: &Value) {
        let unmapped = record.get("record_kind").and_then(Value::as_str) == Some("unmapped");
        if unmapped {
            self.apply_unmapped(record);
            return;
        }
        match record.get("type").and_then(Value::as_str) {
            Some("tool.proposed") => self.apply_proposed(record),
            Some("tool.executed") | Some("receipt.stored") => self.apply_result(record),
            Some("approval.requested") => self.apply_approval_requested(record),
            Some("run.question") | Some("question.asked") => self.apply_question(record),
            Some("question.answered") => self.apply_question_answered(record),
            Some("run.ended") => self.apply_ended(record),
            _ => {}
        }
    }

    fn apply_question(&mut self, record: &Value) {
        if let Some(q) = crate::work::question::parse_question(record) {
            self.close_assistant();
            self.items.push(Item {
                kind: ItemKind::Question(q),
                time: record_time(record),
            });
        }
    }

    fn apply_question_answered(&mut self, record: &Value) {
        if let Some(ans) = crate::work::question::parse_answered(record) {
            self.items
                .retain(|item| !matches!(&item.kind, ItemKind::Question(q) if q.id == ans.id));
            self.items.push(Item {
                kind: ItemKind::QuestionAnswered(ans),
                time: record_time(record),
            });
        }
    }

    fn apply_approval_requested(&mut self, record: &Value) {
        let Some(id) = record
            .pointer("/payload/approval_id")
            .and_then(Value::as_str)
        else {
            return;
        };
        if id.is_empty() || self.has_approval(id) {
            return;
        }
        self.close_assistant();
        self.items.push(Item {
            kind: Approval(id.to_string()),
            time: record_time(record),
        });
    }

    fn has_approval(&self, id: &str) -> bool {
        self.items
            .iter()
            .any(|item| matches!(&item.kind, Approval(existing) if existing == id))
    }

    fn apply_unmapped(&mut self, record: &Value) {
        let update = record
            .get("raw")
            .and_then(|raw| raw.get("params"))
            .and_then(|params| params.get("update"));
        let Some(update) = update else {
            return;
        };
        if update.get("sessionUpdate").and_then(Value::as_str) == Some("agent_message_chunk") {
            if let Some(text) = update
                .get("content")
                .and_then(|content| content.get("text"))
                .and_then(Value::as_str)
            {
                let index = self.open_assistant(record_time(record));
                if let ItemKind::Assistant(body) = &mut self.items[index].kind {
                    body.push_str(text);
                }
            }
        } else if is_turn_cancelled(update) {
            self.close_assistant();
            self.items.push(Item {
                kind: ItemKind::System(SystemKind::TurnCancelled),
                time: record_time(record),
            });
        }
    }

    fn apply_proposed(&mut self, record: &Value) {
        let Some(payload) = record.get("payload") else {
            return;
        };
        let Some(id) = payload.get("tool_call_id").and_then(Value::as_str) else {
            return;
        };
        if id.is_empty() || self.tool_index(id).is_some() {
            return;
        }
        self.close_assistant();
        let name = payload
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("tool")
            .to_string();
        let raw = payload.get("raw_input").unwrap_or(&Value::Null);
        let command = raw
            .get("command")
            .or_else(|| raw.get("url"))
            .or_else(|| raw.get("path"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let status = if self.terminal {
            ToolState::Proposed
        } else {
            ToolState::Running
        };
        self.items.push(Item {
            kind: ItemKind::Tool(ToolView {
                id: id.to_string(),
                name,
                command,
                output: String::new(),
                status,
                approval: None,
            }),
            time: record_time(record),
        });
    }

    fn apply_result(&mut self, record: &Value) {
        let Some(payload) = record.get("payload") else {
            return;
        };
        let receipt = payload.get("receipt");
        let id = receipt
            .and_then(|receipt| receipt.get("tool_call_id"))
            .and_then(Value::as_str)
            .or_else(|| payload.get("tool_call_id").and_then(Value::as_str));
        let Some(id) = id else {
            return;
        };
        let index = self.result_index(payload, id, record_time(record));
        let status = receipt.map(result_status);
        let output = result_output(payload, receipt);
        if let ItemKind::Tool(tool) = &mut self.items[index].kind {
            if let Some(status) = status {
                tool.status = status;
            }
            if let Some(output) = output {
                tool.output = output.to_string();
            }
        }
    }

    fn result_index(&mut self, payload: &Value, id: &str, time: Option<String>) -> usize {
        match self.tool_index(id) {
            Some(index) => index,
            None => {
                let name = payload
                    .get("tool_name")
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_string();
                self.items.push(Item {
                    kind: ItemKind::Tool(ToolView {
                        id: id.to_string(),
                        name,
                        command: String::new(),
                        output: String::new(),
                        status: ToolState::Running,
                        approval: None,
                    }),
                    time,
                });
                self.items.len() - 1
            }
        }
    }

    fn apply_ended(&mut self, record: &Value) {
        let Some(payload) = record.get("payload") else {
            return;
        };
        if let Some(content) = payload.get("content").and_then(Value::as_str) {
            self.ended_text = content.to_string();
        }
        if let Some(matches) = payload.get("content_matches").and_then(Value::as_bool) {
            self.content_matches = matches;
        }
    }

    fn apply_joins(&mut self, joins: &[ToolCallJoin]) {
        let waiting = self.waiting;
        let terminal = self.terminal;
        for join in joins {
            let Some(index) = self.tool_index(&join.tool_call_id) else {
                continue;
            };
            let ItemKind::Tool(tool) = &mut self.items[index].kind else {
                continue;
            };
            apply_join_state(tool, join, waiting, terminal);
        }
    }

    fn finish(&mut self) {
        let ended = self.ended_text.clone();
        let mismatch = !self.content_matches;
        if !ended.is_empty() && !self.has_assistant_text() {
            let index = self.open_assistant(None);
            if let ItemKind::Assistant(body) = &mut self.items[index].kind {
                *body = ended.clone();
            }
        }
        if !ended.is_empty() && mismatch {
            self.items.push(Item {
                kind: ItemKind::System(SystemKind::ContentMismatch),
                time: None,
            });
        }
    }

    fn has_assistant_text(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(&item.kind, ItemKind::Assistant(text) if !text.is_empty()))
    }

    fn tool_index(&self, id: &str) -> Option<usize> {
        self.items
            .iter()
            .position(|item| matches!(&item.kind, ItemKind::Tool(tool) if tool.id == id))
    }
}

fn apply_join_state(tool: &mut ToolView, join: &ToolCallJoin, waiting: bool, terminal: bool) {
    if let Some(receipt) = &join.receipt {
        tool.status = if receipt.kind == "denial" {
            ToolState::Denied
        } else if receipt.outcome == "failed" {
            ToolState::Failed
        } else {
            ToolState::Done
        };
    }
    if let Some(approval) = &join.approval {
        match approval.decision.as_deref() {
            None if waiting => {
                tool.status = ToolState::Parked;
                tool.approval = Some("waiting on you".to_string());
            }
            Some(decision) => {
                tool.approval = Some(format!("approval: {decision}"));
                if decision == "deny" {
                    tool.status = ToolState::Denied;
                }
            }
            _ => {}
        }
    }
    if tool.status == ToolState::Proposed && !terminal && !waiting {
        tool.status = ToolState::Running;
    }
}

fn result_output<'a>(payload: &'a Value, receipt: Option<&'a Value>) -> Option<&'a str> {
    receipt
        .and_then(|receipt| receipt.get("output"))
        .and_then(Value::as_str)
        .or_else(|| {
            payload
                .get("result")
                .and_then(|result| result.get("output"))
                .and_then(Value::as_str)
        })
}

fn result_status(receipt: &Value) -> ToolState {
    match (
        receipt.get("kind").and_then(Value::as_str),
        receipt.get("outcome").and_then(Value::as_str),
    ) {
        (Some("denial"), _) => ToolState::Denied,
        (_, Some("failed")) => ToolState::Failed,
        _ => ToolState::Done,
    }
}

fn is_turn_cancelled(update: &Value) -> bool {
    update.get("name").and_then(Value::as_str) == Some("turn-cancelled")
        && update.get("kind").and_then(Value::as_str) == Some("think")
        && update
            .get("toolCallId")
            .and_then(Value::as_str)
            .is_some_and(|id| id.starts_with("turn-cancelled-"))
}

fn record_time(record: &Value) -> Option<String> {
    record
        .get("occurred_at")
        .and_then(Value::as_str)
        .and_then(short_time)
}

fn short_time(timestamp: &str) -> Option<String> {
    timestamp.get(11..16).map(str::to_string)
}
