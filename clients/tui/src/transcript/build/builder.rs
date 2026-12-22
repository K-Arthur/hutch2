use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{apply_join_state, is_turn_cancelled, record_time, result_output, result_status};
use crate::model::ToolCallJoin;
use crate::transcript::{CostSummary, Item, ItemKind, SystemKind, ToolState, ToolView};
use crate::work::question::QuestionCard;

pub(crate) struct Builder {
    pub(crate) items: Vec<Item>,
    assistant: Option<usize>,
    ended_text: String,
    content_matches: bool,
    terminal: bool,
    waiting: bool,
    tool_indexes: HashMap<String, usize>,
    approval_ids: HashSet<String>,
    joins: HashMap<String, Vec<ToolCallJoin>>,
    has_assistant_text: bool,
    last_tool: Option<usize>,
    pending_questions: Vec<QuestionCard>,
    cost: CostSummary,
}

impl Builder {
    pub(crate) fn new(
        prompt: &str,
        created_at: &str,
        terminal: bool,
        waiting: bool,
        joins: &[ToolCallJoin],
    ) -> Self {
        let mut join_map: HashMap<String, Vec<ToolCallJoin>> = HashMap::new();
        for join in joins {
            join_map
                .entry(join.tool_call_id.clone())
                .or_default()
                .push(join.clone());
        }
        Self {
            items: vec![Item {
                kind: ItemKind::User(prompt.to_string()),
                time: super::short_time(created_at),
            }],
            assistant: None,
            ended_text: String::new(),
            content_matches: true,
            terminal,
            waiting,
            tool_indexes: HashMap::new(),
            approval_ids: HashSet::new(),
            joins: join_map,
            has_assistant_text: false,
            last_tool: None,
            pending_questions: Vec::new(),
            cost: CostSummary::default(),
        }
    }

    pub(crate) fn into_items(mut self) -> Vec<Item> {
        let overlay = self.finish_overlay();
        self.items.extend(overlay);
        self.items
    }

    pub(crate) fn items(&self) -> &[Item] {
        &self.items
    }

    pub(crate) fn finish_overlay(&self) -> Vec<Item> {
        let mut overlay = Vec::new();
        if !self.ended_text.is_empty() && !self.has_assistant_text {
            overlay.push(Item {
                kind: ItemKind::Assistant(self.ended_text.clone()),
                time: None,
            });
        }
        if !self.ended_text.is_empty() && !self.content_matches {
            overlay.push(Item {
                kind: ItemKind::System(SystemKind::ContentMismatch),
                time: None,
            });
        }
        overlay
    }

    pub(crate) fn last_tool(&self) -> Option<usize> {
        self.last_tool
    }

    pub(crate) fn pending_questions(&self) -> &[QuestionCard] {
        &self.pending_questions
    }

    pub(crate) fn cost(&self) -> CostSummary {
        self.cost
    }

    fn open_assistant(&mut self, time: Option<String>) -> usize {
        if let Some(index) = self.assistant {
            return index;
        }
        let index = self.push_item(Item {
            kind: ItemKind::Assistant(String::new()),
            time,
        });
        self.assistant = Some(index);
        index
    }

    fn close_assistant(&mut self) {
        self.assistant = None;
    }

    fn push_item(&mut self, item: Item) -> usize {
        let index = self.items.len();
        self.items.push(item);
        index
    }

    pub(crate) fn apply_record(&mut self, record: &Value) {
        self.cost.note_record(record);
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
            self.pending_questions.push(q.clone());
            self.close_assistant();
            self.push_item(Item {
                kind: ItemKind::Question(q),
                time: record_time(record),
            });
        }
    }

    fn apply_question_answered(&mut self, record: &Value) {
        let Some(ans) = crate::work::question::parse_answered(record) else {
            return;
        };
        let before = self.items.len();
        self.pending_questions.retain(|q| q.id != ans.id);
        self.items
            .retain(|item| !matches!(&item.kind, ItemKind::Question(q) if q.id == ans.id));
        if self.items.len() != before {
            self.rebuild_indexes();
        }
        self.push_item(Item {
            kind: ItemKind::QuestionAnswered(ans),
            time: record_time(record),
        });
    }

    fn apply_approval_requested(&mut self, record: &Value) {
        let Some(id) = record
            .pointer("/payload/approval_id")
            .and_then(Value::as_str)
        else {
            return;
        };
        if id.is_empty() || self.approval_ids.contains(id) {
            return;
        }
        self.close_assistant();
        self.push_item(Item {
            kind: ItemKind::Approval(id.to_string()),
            time: record_time(record),
        });
        self.approval_ids.insert(id.to_string());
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
                    if !body.is_empty() {
                        self.has_assistant_text = true;
                    }
                }
            }
        } else if is_turn_cancelled(update) {
            self.close_assistant();
            self.push_item(Item {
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
        if id.is_empty() || self.tool_indexes.contains_key(id) {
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
        let index = self.push_item(Item {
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
        self.tool_indexes.insert(id.to_string(), index);
        self.last_tool = Some(index);
        self.apply_joins_at(index);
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
        let index = match self.tool_indexes.get(id).copied() {
            Some(index) => index,
            None => {
                let name = payload
                    .get("tool_name")
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_string();
                let index = self.push_item(Item {
                    kind: ItemKind::Tool(ToolView {
                        id: id.to_string(),
                        name,
                        command: String::new(),
                        output: String::new(),
                        status: ToolState::Running,
                        approval: None,
                    }),
                    time: record_time(record),
                });
                self.tool_indexes.insert(id.to_string(), index);
                self.last_tool = Some(index);
                index
            }
        };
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
        self.apply_joins_at(index);
    }

    fn apply_joins_at(&mut self, index: usize) {
        let Some(id) = (match &self.items[index].kind {
            ItemKind::Tool(tool) => Some(tool.id.clone()),
            _ => None,
        }) else {
            return;
        };
        let Some(joins) = self.joins.get(&id) else {
            return;
        };
        let waiting = self.waiting;
        let terminal = self.terminal;
        if let ItemKind::Tool(tool) = &mut self.items[index].kind {
            for join in joins {
                apply_join_state(tool, join, waiting, terminal);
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

    fn rebuild_indexes(&mut self) {
        self.tool_indexes.clear();
        self.approval_ids.clear();
        self.last_tool = None;
        self.has_assistant_text = false;
        self.pending_questions.clear();
        for (index, item) in self.items.iter().enumerate() {
            match &item.kind {
                ItemKind::Tool(tool) => {
                    self.tool_indexes.insert(tool.id.clone(), index);
                    self.last_tool = Some(index);
                }
                ItemKind::Approval(id) => {
                    self.approval_ids.insert(id.clone());
                }
                ItemKind::Assistant(text) if !text.is_empty() => {
                    self.has_assistant_text = true;
                }
                ItemKind::Question(q) => {
                    self.pending_questions.push(q.clone());
                }
                _ => {}
            }
        }
    }
}
