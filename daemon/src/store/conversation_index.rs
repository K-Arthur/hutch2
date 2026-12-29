//! In-memory projection of the C3 1.6 conversation records, rebuilt from the
//! transcript at open and kept current on every append. Nothing here is a
//! second source of truth: every field is folded from stored records.

use std::collections::HashMap;
use std::sync::Arc;

use crate::json::Json;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Participant {
    pub kind: String,
    pub id: String,
    pub role: String,
    pub joined_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTurn {
    pub turn_id: String,
    pub agent_id: String,
    pub message_id: String,
    pub run_id: Option<String>,
    pub deadline: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSession {
    pub acp_session_id: Option<String>,
    pub lost: bool,
}

#[derive(Clone, Debug)]
pub struct ConversationMeta {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub lead_agent_id: Option<String>,
    pub mention_rule: String,
    pub parent_id: Option<String>,
    pub origin: Json,
    pub created_at: String,
    pub updated_at: String,
    pub archived: bool,
    pub participants: Vec<Participant>,
    pub message_count: u64,
    pub last_message: Option<Json>,
    pub last_seq: u64,
    pub open_turns: Vec<OpenTurn>,
    pub sessions: HashMap<String, AgentSession>,
}

impl ConversationMeta {
    /// Agents currently in the conversation, lead first.
    pub fn agents(&self) -> Vec<String> {
        let mut agents: Vec<&Participant> = self
            .participants
            .iter()
            .filter(|item| item.kind == "agent")
            .collect();
        let lead = self.lead_agent_id.as_deref();
        agents.sort_by_key(|item| (Some(item.id.as_str()) != lead, item.joined_seq));
        agents.into_iter().map(|item| item.id.clone()).collect()
    }

    pub fn origin_key(&self) -> Option<&str> {
        self.origin.get("key").and_then(Json::as_str)
    }
}

#[derive(Default)]
pub struct ConversationIndex {
    by_id: HashMap<String, Entry>,
    order: Vec<String>,
    by_key: HashMap<String, String>,
}

struct Entry {
    meta: ConversationMeta,
    events: Vec<Arc<Json>>,
}

impl ConversationIndex {
    pub fn next_seq(&self, conversation_id: &str) -> Option<u64> {
        self.by_id
            .get(conversation_id)
            .map(|entry| entry.meta.last_seq + 1)
    }

    pub fn get(&self, conversation_id: &str) -> Option<&ConversationMeta> {
        self.by_id.get(conversation_id).map(|entry| &entry.meta)
    }

    pub fn by_key(&self, key: &str) -> Option<&ConversationMeta> {
        self.by_key.get(key).and_then(|id| self.get(id))
    }

    /// Newest activity first.
    pub fn list(&self) -> Vec<&ConversationMeta> {
        let mut items: Vec<&ConversationMeta> =
            self.order.iter().filter_map(|id| self.get(id)).collect();
        items.sort_by(|left, right| {
            right
                .updated_at
                .cmp(&left.updated_at)
                .then_with(|| right.id.cmp(&left.id))
        });
        items
    }

    pub fn events_after(&self, conversation_id: &str, after: u64, limit: usize) -> Vec<Json> {
        let Some(entry) = self.by_id.get(conversation_id) else {
            return Vec::new();
        };
        let start = entry
            .events
            .partition_point(|event| conv_seq(event) <= after);
        entry.events[start..]
            .iter()
            .take(limit)
            .map(|event| (**event).clone())
            .collect()
    }

    pub fn observe(&mut self, record: &Arc<Json>) {
        let Some(event_type) = record.get("type").and_then(Json::as_str) else {
            return;
        };
        let Some(payload) = record.get("payload") else {
            return;
        };
        let Some(id) = payload.get("conversation_id").and_then(Json::as_str) else {
            return;
        };
        let at = record
            .get("occurred_at")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        if event_type == "conversation.created" {
            self.create(id, payload, &at);
        }
        let Some(entry) = self.by_id.get_mut(id) else {
            return;
        };
        entry.meta.last_seq = entry.meta.last_seq.max(conv_seq(record));
        entry.meta.updated_at = at;
        fold(&mut entry.meta, event_type, payload);
        entry.events.push(Arc::clone(record));
    }

    fn create(&mut self, id: &str, payload: &Json, at: &str) {
        if self.by_id.contains_key(id) {
            return;
        }
        let meta = ConversationMeta {
            id: id.to_string(),
            kind: text(payload, "kind"),
            title: text(payload, "title"),
            lead_agent_id: optional(payload, "lead_agent_id"),
            mention_rule: text(payload, "mention_rule"),
            parent_id: optional(payload, "parent_id"),
            origin: payload.get("origin").cloned().unwrap_or(Json::Null),
            created_at: at.to_string(),
            updated_at: at.to_string(),
            archived: false,
            participants: Vec::new(),
            message_count: 0,
            last_message: None,
            last_seq: 0,
            open_turns: Vec::new(),
            sessions: HashMap::new(),
        };
        if let Some(key) = meta.origin_key() {
            self.by_key.insert(key.to_string(), id.to_string());
        }
        self.order.push(id.to_string());
        self.by_id.insert(
            id.to_string(),
            Entry {
                meta,
                events: Vec::new(),
            },
        );
    }
}

fn fold(meta: &mut ConversationMeta, event_type: &str, payload: &Json) {
    match event_type {
        "conversation.updated" => {
            if payload.get("title").is_some() {
                meta.title = text(payload, "title");
            }
            if payload.get("lead_agent_id").is_some() {
                meta.lead_agent_id = optional(payload, "lead_agent_id");
            }
            if payload.get("mention_rule").is_some() {
                meta.mention_rule = text(payload, "mention_rule");
            }
        }
        "conversation.archived" => {
            meta.archived = payload.get("archived").and_then(Json::as_bool) == Some(true);
        }
        "participant.joined" | "participant.left" => fold_participant(meta, event_type, payload),
        "message.posted" => {
            meta.message_count += 1;
            meta.last_message = Some(payload.clone());
        }
        "turn.queued" | "turn.started" | "turn.ended" => fold_turn(meta, event_type, payload),
        "session.opened" | "session.reopened" | "session.lost" => {
            let agent = text(payload, "agent_id");
            meta.sessions.insert(
                agent,
                AgentSession {
                    acp_session_id: optional(payload, "acp_session_id"),
                    lost: event_type == "session.lost",
                },
            );
        }
        _ => {}
    }
}

fn fold_participant(meta: &mut ConversationMeta, event_type: &str, payload: &Json) {
    let Some(participant) = payload.get("participant") else {
        return;
    };
    let kind = text(participant, "kind");
    let id = text(participant, "id");
    meta.participants
        .retain(|item| !(item.kind == kind && item.id == id));
    if event_type == "participant.joined" {
        meta.participants.push(Participant {
            kind,
            id,
            role: text(payload, "role"),
            joined_seq: conv_seq_of(payload),
        });
    }
}

fn fold_turn(meta: &mut ConversationMeta, event_type: &str, payload: &Json) {
    let turn_id = text(payload, "turn_id");
    match event_type {
        "turn.queued" => meta.open_turns.push(OpenTurn {
            turn_id,
            agent_id: text(payload, "agent_id"),
            message_id: text(payload, "message_id"),
            run_id: None,
            deadline: optional(payload, "deadline"),
        }),
        "turn.started" => {
            if let Some(turn) = meta.open_turns.iter_mut().find(|t| t.turn_id == turn_id) {
                turn.run_id = optional(payload, "run_id");
            }
        }
        _ => meta.open_turns.retain(|turn| turn.turn_id != turn_id),
    }
}

fn conv_seq(record: &Json) -> u64 {
    record.get("payload").map(conv_seq_of).unwrap_or(0)
}

fn conv_seq_of(payload: &Json) -> u64 {
    payload.get("conv_seq").and_then(Json::as_u64).unwrap_or(0)
}

fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn optional(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}
