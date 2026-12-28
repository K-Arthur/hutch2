//! Conversation operations: create, rename, archive, post and cancel. Each
//! writes C3 records first and changes in-memory state only after the store
//! accepted them, so a failed append leaves nothing half done.

use std::sync::atomic::Ordering;

use crate::json::Json;
use crate::store::{ConversationMeta, EventType, StoreError};

use super::queue::{MAX_QUEUED, QueuedTurn};
use super::{ConversationError, Conversations, MAX_MESSAGE_BYTES, SOURCE, TurnExtras, lock};

#[derive(Clone, Debug)]
pub struct CreateRequest {
    pub kind: String,
    pub agent_id: String,
    pub title: Option<String>,
    /// `chan:<channel>:<account>:<peer>` or `routine:<agent>`, for the
    /// conversations Hutch finds again by key.
    pub key: Option<String>,
    pub peer: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PostRequest {
    pub author_kind: &'static str,
    pub author_id: Option<String>,
    pub text: String,
    /// What the agent is sent, when it differs from the stored text.
    pub prompt: Option<String>,
    pub in_reply_to: Option<String>,
    pub deadline: Option<String>,
    pub extras: TurnExtras,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posted {
    pub message_id: String,
    pub turns: Vec<(String, String)>,
}

const KINDS: &[&str] = &["dm", "routine", "channel"];

impl Conversations {
    pub(crate) fn mint(&self, prefix: &str) -> String {
        format!(
            "{prefix}-{:013}-{:06}",
            crate::time::unix_millis(),
            self.counter.fetch_add(1, Ordering::SeqCst)
        )
    }

    pub(crate) fn append(
        &self,
        event_type: EventType,
        conversation_id: &str,
        entries: Vec<(&str, Json)>,
    ) -> Result<Json, ConversationError> {
        let now = crate::time::now_rfc3339();
        self.store
            .append_conversation(event_type, conversation_id, &now, SOURCE, entries)
            .map_err(store_error)
    }

    pub fn create(&self, request: CreateRequest) -> Result<ConversationMeta, ConversationError> {
        if !KINDS.contains(&request.kind.as_str()) {
            return Err(ConversationError::new(
                400,
                "unsupported_kind",
                format!("kind must be one of {}", KINDS.join(", ")),
            ));
        }
        self.require_agent(&request.agent_id)?;
        if let Some(key) = request.key.as_deref()
            && let Some(existing) = self.store.conversation_by_key(key).map_err(store_error)?
        {
            return Ok(existing);
        }
        let id = self.mint("conv");
        let title = request
            .title
            .clone()
            .unwrap_or_else(|| "New chat".to_string());
        let origin = match &request.key {
            Some(key) => Json::object(vec![("key", Json::string(key))]),
            None => Json::Null,
        };
        self.append(
            EventType::ConversationCreated,
            &id,
            vec![
                ("kind", Json::string(&request.kind)),
                ("title", Json::string(title.trim())),
                ("lead_agent_id", Json::string(&request.agent_id)),
                ("mention_rule", Json::string("lead")),
                ("parent_id", Json::Null),
                ("origin", origin),
            ],
        )?;
        self.join(&id, "agent", &request.agent_id, "lead")?;
        if let Some(peer) = request.peer.as_deref() {
            self.join(&id, "peer", peer, "peer")?;
        }
        self.get(&id)
    }

    pub(crate) fn join(
        &self,
        id: &str,
        kind: &str,
        participant: &str,
        role: &str,
    ) -> Result<(), ConversationError> {
        self.append(
            EventType::ParticipantJoined,
            id,
            vec![
                (
                    "participant",
                    Json::object(vec![
                        ("kind", Json::string(kind)),
                        ("id", Json::string(participant)),
                    ]),
                ),
                ("role", Json::string(role)),
            ],
        )
        .map(|_| ())
    }

    pub fn get(&self, id: &str) -> Result<ConversationMeta, ConversationError> {
        self.store
            .conversation(id)
            .map_err(store_error)?
            .ok_or_else(|| {
                ConversationError::new(404, "conversation_not_found", "conversation not found")
            })
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<ConversationMeta, ConversationError> {
        self.get(id)?;
        let title = title.trim();
        if title.is_empty() || title.len() > 200 {
            return Err(ConversationError::new(
                400,
                "invalid_title",
                "title must be 1 to 200 bytes",
            ));
        }
        self.append(
            EventType::ConversationUpdated,
            id,
            vec![("title", Json::string(title))],
        )?;
        self.get(id)
    }

    /// Archiving cancels running turns, drops waiting ones and closes the
    /// conversation's engine sessions; restoring only clears the mark.
    pub fn set_archived(
        &self,
        id: &str,
        archived: bool,
    ) -> Result<ConversationMeta, ConversationError> {
        let meta = self.get(id)?;
        if meta.archived == archived {
            return Ok(meta);
        }
        if archived {
            self.cancel(id)?;
        }
        self.append(
            EventType::ConversationArchived,
            id,
            vec![("archived", Json::from(archived))],
        )?;
        if archived && let Some(runner) = self.runner.get() {
            runner.close_sessions(id);
        }
        self.get(id)
    }

    pub fn post(&self, id: &str, request: PostRequest) -> Result<Posted, ConversationError> {
        let posted = self.post_quietly(id, request)?;
        self.wake();
        Ok(posted)
    }

    /// Stores the message and queues its turns without waking the
    /// dispatcher, so the caller can start a turn itself first.
    pub(crate) fn post_quietly(
        &self,
        id: &str,
        request: PostRequest,
    ) -> Result<Posted, ConversationError> {
        let meta = self.get(id)?;
        check_post(&meta, &request)?;
        let targets = meta.agents();
        {
            let queue = lock(&self.queue);
            if let Some(agent) = targets
                .iter()
                .find(|agent| queue.waiting_for(id, agent) >= MAX_QUEUED)
            {
                return Err(ConversationError::new(
                    429,
                    "queue_full",
                    format!("{MAX_QUEUED} messages are already waiting for {agent}"),
                ));
            }
        }
        let message_id = self.mint("msg");
        self.append(
            EventType::MessagePosted,
            id,
            message_entries(&message_id, &request),
        )?;
        let mut turns = Vec::new();
        for agent in &targets {
            let turn = self.queue_turn(&meta, agent, &message_id, &request)?;
            turns.push((turn, agent.clone()));
        }
        Ok(Posted { message_id, turns })
    }

    fn queue_turn(
        &self,
        meta: &ConversationMeta,
        agent: &str,
        message_id: &str,
        request: &PostRequest,
    ) -> Result<String, ConversationError> {
        let turn_id = self.mint("turn");
        self.append(
            EventType::TurnQueued,
            &meta.id,
            vec![
                ("turn_id", Json::string(&turn_id)),
                ("agent_id", Json::string(agent)),
                ("message_id", Json::string(message_id)),
                ("deadline", Json::from(request.deadline.clone())),
            ],
        )?;
        lock(&self.queue).push(QueuedTurn {
            turn_id: turn_id.clone(),
            conversation_id: meta.id.clone(),
            agent_id: agent.to_string(),
            message_id: message_id.to_string(),
            prompt: request
                .prompt
                .clone()
                .unwrap_or_else(|| request.text.clone()),
            deadline: request.deadline.clone(),
            extras: request.extras.clone(),
        });
        Ok(turn_id)
    }

    /// Cancels the conversation's running turns and drops its waiting ones.
    /// `turn.ended` for a running turn follows when its run ends.
    pub fn cancel(&self, id: &str) -> Result<(Vec<String>, Vec<String>), ConversationError> {
        self.get(id)?;
        let (running, dropped) = {
            let mut queue = lock(&self.queue);
            queue.cancel_starting(id);
            (queue.active_in(id), queue.drain_conversation(id))
        };
        let mut dropped_ids = Vec::new();
        for turn in dropped {
            self.end_turn(&turn, None, "dropped", Some("cancelled before it started"))?;
            dropped_ids.push(turn.turn_id);
        }
        let mut cancelled = Vec::new();
        if let Some(runner) = self.runner.get() {
            for active in running {
                runner
                    .cancel(&active.run_id)
                    .map_err(|message| ConversationError::new(502, "backend_error", message))?;
                cancelled.push(active.run_id);
            }
        }
        Ok((cancelled, dropped_ids))
    }

    pub(crate) fn end_turn(
        &self,
        turn: &QueuedTurn,
        run_id: Option<&str>,
        stop_reason: &str,
        detail: Option<&str>,
    ) -> Result<(), ConversationError> {
        let mut entries = vec![
            ("turn_id", Json::string(&turn.turn_id)),
            ("agent_id", Json::string(&turn.agent_id)),
            ("run_id", Json::from(run_id.map(str::to_string))),
            ("stop_reason", Json::string(stop_reason)),
        ];
        if let Some(detail) = detail {
            entries.push(("detail", Json::string(detail)));
        }
        self.append(EventType::TurnEnded, &turn.conversation_id, entries)
            .map(|_| ())
    }

    fn require_agent(&self, agent_id: &str) -> Result<(), ConversationError> {
        let archived = crate::bots::lifecycle::is_archived(&self.app_data, agent_id)
            .map_err(|message| ConversationError::new(500, "agent_state_unreadable", message))?;
        if archived {
            return Err(ConversationError::new(
                409,
                "agent_archived",
                format!("agent {agent_id} is archived"),
            ));
        }
        let config = crate::bots::config::load_optional(&self.app_data, agent_id)
            .map_err(|message| ConversationError::new(500, "agent_config_invalid", message))?;
        if config.is_none() && agent_id != crate::bots::config::MAIN_BOT_ID {
            return Err(ConversationError::new(
                404,
                "unknown_bot",
                format!("unknown agent {agent_id}"),
            ));
        }
        Ok(())
    }
}

fn check_post(meta: &ConversationMeta, request: &PostRequest) -> Result<(), ConversationError> {
    if meta.archived {
        return Err(ConversationError::new(
            409,
            "conversation_archived",
            "restore the conversation to post in it",
        ));
    }
    if request.text.trim().is_empty() {
        return Err(ConversationError::new(
            400,
            "empty_message",
            "a message needs text",
        ));
    }
    if request.text.len() > MAX_MESSAGE_BYTES {
        return Err(ConversationError::new(
            413,
            "message_too_large",
            format!("a message is at most {MAX_MESSAGE_BYTES} bytes"),
        ));
    }
    if request.author_kind == "peer" {
        let peer = request.author_id.as_deref().unwrap_or("");
        let member = meta
            .participants
            .iter()
            .any(|item| item.kind == "peer" && item.id == peer);
        if !member {
            return Err(ConversationError::new(
                403,
                "peer_not_member",
                "a peer can post only in its own conversation",
            ));
        }
    }
    Ok(())
}

pub(crate) fn message_entries<'a>(message_id: &str, request: &PostRequest) -> Vec<(&'a str, Json)> {
    vec![
        ("message_id", Json::string(message_id)),
        (
            "author",
            Json::object(vec![
                ("kind", Json::string(request.author_kind)),
                ("id", Json::from(request.author_id.clone())),
            ]),
        ),
        ("content", text_content(&request.text)),
        ("mentions", Json::Array(Vec::new())),
        ("in_reply_to", Json::from(request.in_reply_to.clone())),
        ("run_id", Json::Null),
    ]
}

pub(crate) fn text_content(text: &str) -> Json {
    Json::Array(vec![Json::object(vec![
        ("type", Json::string("text")),
        ("text", Json::string(text)),
    ])])
}

pub(crate) fn store_error(error: StoreError) -> ConversationError {
    ConversationError::new(500, "transcript_unavailable", error.to_string())
}
