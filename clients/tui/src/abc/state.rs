//! What the agents, conversations and bot-package screens show, and how a
//! record from the conversation stream changes it. Records are applied by
//! `conv_seq`: a repeated or late record changes nothing, so a reconnect that
//! replays from the last seen number cannot duplicate a message.
use std::collections::BTreeSet;

use serde_json::Value;

use super::dialog::Dialog;
use super::model::{
    AgentRow, Author, Conversation, HandoffNote, Message, OpenTurn, Package, Participant, Template,
};
use crate::app::Screen;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KindFilter {
    #[default]
    All,
    Direct,
    Group,
    Job,
}

impl KindFilter {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Direct,
            Self::Direct => Self::Group,
            Self::Group => Self::Job,
            Self::Job => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Direct => "direct",
            Self::Group => "groups",
            Self::Job => "jobs",
        }
    }

    pub fn query(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Direct => Some("dm"),
            Self::Group => Some("group"),
            Self::Job => Some("job"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    #[default]
    Connecting,
    Live,
    Lost(String),
}

/// One tool call of a running turn, as the run's own events report it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolLine {
    pub run_id: String,
    pub call_id: String,
    pub name: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenConversation {
    pub conversation: Conversation,
    pub messages: Vec<Message>,
    pub seq: u64,
    pub connection: Connection,
    pub tools: Vec<ToolLine>,
    pub marked: BTreeSet<String>,
    /// A message picked with alt+up/down, for marking or reading.
    pub cursor: Option<usize>,
    pub draft: String,
    pub mention: usize,
    pub sending: bool,
    pub handoff: Option<HandoffNote>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct AbcState {
    pub agents: Vec<AgentRow>,
    pub archived_agents: Vec<AgentRow>,
    pub agents_error: Option<String>,
    pub show_archived: bool,
    pub archived_selected: usize,
    pub templates: Vec<Template>,
    pub conversations: Vec<Conversation>,
    pub conversations_error: Option<String>,
    pub conversations_loading: bool,
    pub list_selected: usize,
    pub kind: KindFilter,
    pub list_archived: bool,
    pub filter: String,
    pub filtering: bool,
    pub open: Option<OpenConversation>,
    /// Hand-off notes for job conversations opened from here, by id.
    pub handoffs: Vec<(String, HandoffNote)>,
    pub packages: Vec<Package>,
    pub packages_error: Option<String>,
    pub package_selected: usize,
    pub dialog: Option<Dialog>,
    /// Where Conversations and an open conversation go back to.
    pub list_back: Option<Screen>,
    pub conversation_back: Option<Screen>,
    /// The conversation being loaded, by id or `direct:<agent>`.
    pub opening: Option<String>,
    /// The agent whose job, instructions and delegates are being edited.
    pub editor: Option<super::editor::AgentEditor>,
}

impl AbcState {
    pub fn agent(&self, id: &str) -> Option<&AgentRow> {
        self.agents
            .iter()
            .chain(self.archived_agents.iter())
            .find(|agent| agent.id == id)
    }

    pub fn agent_label(&self, id: &str) -> String {
        self.agent(id)
            .map_or_else(|| id.to_string(), |agent| agent.label().to_string())
    }

    /// The conversations the list shows after the typed filter.
    pub fn visible_conversations(&self) -> Vec<&Conversation> {
        let needle = self.filter.trim().to_lowercase();
        self.conversations
            .iter()
            .filter(|conversation| {
                needle.is_empty() || {
                    let last = conversation
                        .last_message
                        .as_ref()
                        .map_or("", |message| message.text.as_str());
                    format!("{} {last}", conversation.title)
                        .to_lowercase()
                        .contains(&needle)
                }
            })
            .collect()
    }

    pub fn list_query(&self) -> String {
        let archived = if self.list_archived { "true" } else { "false" };
        let mut query = format!("limit=50&archived={archived}");
        if let Some(kind) = self.kind.query() {
            query.push_str(&format!("&kind={kind}"));
        }
        query
    }
}

impl OpenConversation {
    pub fn new(conversation: Conversation, messages: Vec<Message>) -> Self {
        let seq = conversation.conv_seq.max(
            messages
                .iter()
                .map(|message| message.conv_seq)
                .max()
                .unwrap_or(0),
        );
        Self {
            conversation,
            messages,
            seq,
            ..Self::default()
        }
    }

    pub fn running(&self) -> bool {
        !self.conversation.open_turns.is_empty()
    }

    /// Applies one conversation record. Returns false when it was already seen.
    pub fn apply(&mut self, record: &Value) -> bool {
        let payload = record.get("payload").unwrap_or(&Value::Null);
        let seq = payload.get("conv_seq").and_then(Value::as_u64).unwrap_or(0);
        if seq == 0 || seq <= self.seq {
            return false;
        }
        self.seq = seq;
        let kind = record.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "message.posted" => self.add_message(record, payload, seq),
            "participant.joined" | "participant.left" => self.member(kind, payload),
            "conversation.updated" => self.updated(payload),
            "conversation.archived" => self.conversation.archived = true,
            "turn.queued" | "turn.started" | "turn.ended" => self.turn(kind, payload),
            _ => {}
        }
        true
    }

    fn add_message(&mut self, record: &Value, payload: &Value, seq: u64) {
        let id = text(payload, "message_id");
        if id.is_empty() || self.messages.iter().any(|message| message.id == id) {
            return;
        }
        let content = payload.get("content").and_then(Value::as_array);
        let body = content
            .map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|block| block.get("text").and_then(Value::as_str))
                    .collect::<String>()
            })
            .unwrap_or_default();
        let author = payload.get("author").cloned().unwrap_or(Value::Null);
        let message = Message {
            id,
            conv_seq: seq,
            author: serde_json::from_value::<Author>(author).unwrap_or_default(),
            text: body,
            mentions: strings(payload.get("mentions")),
            in_reply_to: payload
                .get("in_reply_to")
                .and_then(Value::as_str)
                .map(str::to_string),
            run_id: payload
                .get("run_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            created_at: text(record, "occurred_at"),
        };
        self.conversation.message_count += 1;
        self.messages.push(message);
    }

    fn member(&mut self, kind: &str, payload: &Value) {
        let participant = payload.get("participant").unwrap_or(&Value::Null);
        let id = text(participant, "id");
        let participants = &mut self.conversation.participants;
        participants.retain(|existing| existing.id != id);
        if kind == "participant.joined" {
            participants.push(Participant {
                kind: text(participant, "kind"),
                id,
                role: text(payload, "role"),
            });
        }
    }

    fn updated(&mut self, payload: &Value) {
        if let Some(title) = payload.get("title").and_then(Value::as_str) {
            self.conversation.title = title.to_string();
        }
        if let Some(rule) = payload.get("mention_rule").and_then(Value::as_str) {
            self.conversation.mention_rule = rule.to_string();
        }
        if let Some(lead) = payload.get("lead_agent_id") {
            let lead = lead.as_str().map(str::to_string);
            for participant in &mut self.conversation.participants {
                if participant.role == "lead" || Some(&participant.id) == lead.as_ref() {
                    participant.role = if Some(&participant.id) == lead.as_ref() {
                        "lead".to_string()
                    } else {
                        "member".to_string()
                    };
                }
            }
            self.conversation.lead_agent_id = lead;
        }
    }

    fn turn(&mut self, kind: &str, payload: &Value) {
        let turn_id = text(payload, "turn_id");
        let turns = &mut self.conversation.open_turns;
        if kind == "turn.ended" {
            if let Some(run_id) = turns
                .iter()
                .find(|turn| turn.turn_id == turn_id)
                .and_then(|turn| turn.run_id.clone())
            {
                self.tools.retain(|line| line.run_id != run_id);
            }
            turns.retain(|turn| turn.turn_id != turn_id);
            return;
        }
        let run_id = payload
            .get("run_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        let state = if kind == "turn.started" {
            "running"
        } else {
            "queued"
        };
        if let Some(turn) = turns.iter_mut().find(|turn| turn.turn_id == turn_id) {
            turn.state = state.to_string();
            if run_id.is_some() {
                turn.run_id = run_id;
            }
            return;
        }
        turns.push(OpenTurn {
            turn_id,
            agent_id: text(payload, "agent_id"),
            message_id: text(payload, "message_id"),
            run_id,
            state: state.to_string(),
        });
    }

    /// A tool record from a running turn's run stream.
    pub fn apply_run(&mut self, record: &Value) {
        let kind = record.get("type").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "tool.proposed" | "tool.executed") {
            return;
        }
        let payload = record.get("payload").unwrap_or(&Value::Null);
        let line = ToolLine {
            run_id: text(record, "run_id"),
            call_id: text(payload, "tool_call_id"),
            name: text(payload, "tool_name"),
            status: text(payload, "status"),
        };
        if let Some(existing) = self
            .tools
            .iter_mut()
            .find(|item| item.call_id == line.call_id)
        {
            *existing = line;
        } else {
            self.tools.push(line);
        }
        let extra = self.tools.len().saturating_sub(6);
        self.tools.drain(..extra);
    }
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}
