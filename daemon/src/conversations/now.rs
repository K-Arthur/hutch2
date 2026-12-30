//! Posting from Hutch itself, for channel peers, routines and triggers:
//! the message is stored and its turn starts at once when the agent is free,
//! so the caller can record the run it started, or waits in the queue when
//! the agent is answering something else.

use crate::store::EventType;

use super::dispatch::Launch;
use super::ops::{CreateRequest, PostRequest};
use super::records::{check_post, message_entries};
use super::{ConversationError, Conversations, lock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PostOutcome {
    /// The turn's run started.
    Started { message_id: String, run_id: String },
    /// The turn waits for the agent; it starts when the agent is free.
    Queued { message_id: String, turn_id: String },
    /// The turn could not start and was ended; see its `turn.ended`.
    Ended {
        message_id: String,
        turn_id: String,
        detail: String,
    },
}

impl Conversations {
    /// The conversation Hutch keeps under `key`, created on first use.
    pub fn keyed(&self, request: CreateRequest) -> Result<String, ConversationError> {
        self.create(request).map(|meta| meta.id)
    }

    /// Posts into a one-agent conversation and starts the turn now if the
    /// agent is free.
    pub fn post_now(
        &self,
        id: &str,
        request: PostRequest,
    ) -> Result<PostOutcome, ConversationError> {
        let posted = self.post_quietly(id, request)?;
        let Some((turn_id, _)) = posted.turns.first().cloned() else {
            return Err(ConversationError::new(
                409,
                "no_agent",
                "the conversation has no agent to answer",
            ));
        };
        let message_id = posted.message_id;
        let taken = lock(&self.queue).take(&turn_id);
        let outcome = match (self.runner.get().cloned(), taken) {
            (Some(runner), Some(turn)) => match self.launch(&runner, turn) {
                Launch::Started(run_id) => PostOutcome::Started { message_id, run_id },
                Launch::Waiting { .. } => PostOutcome::Queued {
                    message_id,
                    turn_id,
                },
                Launch::Ended(detail) => PostOutcome::Ended {
                    message_id,
                    turn_id,
                    detail,
                },
            },
            (None, Some(turn)) => {
                lock(&self.queue).restore(turn);
                PostOutcome::Queued {
                    message_id,
                    turn_id,
                }
            }
            (_, None) => PostOutcome::Queued {
                message_id,
                turn_id,
            },
        };
        self.wake();
        Ok(outcome)
    }

    /// Posts a message from Hutch itself into a conversation without queuing
    /// or starting an agent turn. Used for routine results and failure alerts.
    pub fn post_notice(
        &self,
        id: &str,
        author_id: &str,
        text: &str,
    ) -> Result<String, ConversationError> {
        let meta = self.get(id)?;
        let request = PostRequest {
            author_kind: "hutch",
            author_id: Some(author_id.to_string()),
            text: text.to_string(),
            prompt: None,
            in_reply_to: None,
            deadline: None,
            extras: Default::default(),
        };
        check_post(&meta, &request)?;
        let message_id = self.mint("msg");
        self.append(
            EventType::MessagePosted,
            id,
            message_entries(&message_id, &request, &[]),
        )?;
        Ok(message_id)
    }

    /// Whether the agent is answering or about to answer a turn.
    pub fn agent_busy(&self, agent_id: &str) -> bool {
        lock(&self.queue).agent_busy(agent_id)
    }
}
