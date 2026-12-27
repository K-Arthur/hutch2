//! Hand-off: a new job conversation for one agent that carries only the
//! items the person declared from a parent conversation.
//!
//! The items are resolved with `bots::handoff::Handoff::resolve`, so the rules
//! the CLI-only path had (known items, each once, a task) still hold, but the
//! job's turn now runs like any other: through the engine with the agent's
//! own session, tools, workspace and policy. The job's stated intent is the
//! task the person typed, never the handed-over items.

use crate::bots::handoff::{ChatItem, Handoff, HandoffDeclaration, MainChat};
use crate::json::Json;
use crate::store::{ConversationMeta, EventType};

use super::ops::{PostRequest, Posted, text_content};
use super::{ConversationError, Conversations, RunRecordSpec, TurnExtras};

/// Items one hand-off may carry.
pub const MAX_HANDOFF_ITEMS: usize = 20;
/// Longest task text, in bytes.
const MAX_TASK_BYTES: usize = 4 * 1024;
/// The handed-over items' text together, in bytes.
const MAX_CARRIED_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct HandoffRequest {
    pub agent_id: String,
    pub task: String,
    pub item_ids: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct HandedOff {
    pub job: ConversationMeta,
    pub posted: Posted,
    pub handoff: Handoff,
}

impl Conversations {
    pub fn handoff(
        &self,
        parent_id: &str,
        request: HandoffRequest,
    ) -> Result<HandedOff, ConversationError> {
        let parent = self.get(parent_id)?;
        if parent.archived {
            return Err(ConversationError::new(
                409,
                "conversation_archived",
                "restore the conversation to hand off from it",
            ));
        }
        check_request(&request)?;
        self.require_agent(&request.agent_id)?;
        let chat = self.main_chat(&parent)?;
        let handoff = Handoff::resolve(
            &chat,
            &HandoffDeclaration {
                from_chat: parent.id.clone(),
                to_bot: request.agent_id.clone(),
                task: request.task.clone(),
                item_ids: request.item_ids.clone(),
            },
        )
        .map_err(|message| ConversationError::new(400, "invalid_handoff", message))?;
        let carried: usize = handoff.items.iter().map(|item| item.content.len()).sum();
        if carried > MAX_CARRIED_BYTES {
            return Err(ConversationError::new(
                413,
                "handoff_too_large",
                format!("the handed-over items are at most {MAX_CARRIED_BYTES} bytes together"),
            ));
        }
        let job_id = self.open_job(&parent, &request)?;
        let posted = self.post_task(&job_id, &handoff)?;
        self.note_handoff(&parent.id, &request.agent_id, &job_id)?;
        Ok(HandedOff {
            job: self.get(&job_id)?,
            posted,
            handoff,
        })
    }

    /// The task as the person's message, with the items in the prompt only.
    fn post_task(&self, job_id: &str, handoff: &Handoff) -> Result<Posted, ConversationError> {
        let mut prompt = handoff.task.clone();
        if !handoff.items.is_empty() {
            prompt.push_str("\n\nItems handed over from the earlier conversation:\n\n");
            prompt.push_str(&handoff.entries().join("\n\n"));
        }
        self.post(
            job_id,
            PostRequest {
                author_kind: "user",
                author_id: None,
                text: handoff.task.clone(),
                prompt: Some(prompt),
                in_reply_to: None,
                deadline: None,
                extras: TurnExtras {
                    run_record: Some(RunRecordSpec {
                        source: "hutch:handoff",
                        reason: "job-chat hand-off",
                        raw: handoff.to_json(),
                    }),
                    ..Default::default()
                },
            },
        )
    }

    /// The parent's messages as hand-off items: id, who wrote it, its text.
    fn main_chat(&self, parent: &ConversationMeta) -> Result<MainChat, ConversationError> {
        let records = self
            .store
            .conversation_events(&parent.id, 0, usize::MAX)
            .map_err(super::ops::store_error)?;
        let items = records
            .iter()
            .filter(|record| record.get("type").and_then(Json::as_str) == Some("message.posted"))
            .filter_map(|record| record.get("payload"))
            .filter_map(|payload| {
                let line = super::reply::seed_line(payload)?;
                let (label, content) = line.split_once(": ")?;
                Some(ChatItem {
                    id: payload.get("message_id")?.as_str()?.to_string(),
                    label: label.to_string(),
                    content: content.to_string(),
                })
            })
            .collect();
        Ok(MainChat {
            chat_id: parent.id.clone(),
            items,
        })
    }

    fn open_job(
        &self,
        parent: &ConversationMeta,
        request: &HandoffRequest,
    ) -> Result<String, ConversationError> {
        let id = self.mint("conv");
        let title: String = request.task.trim().chars().take(60).collect();
        self.append(
            EventType::ConversationCreated,
            &id,
            vec![
                ("kind", Json::string("job")),
                ("title", Json::string(title.trim())),
                ("lead_agent_id", Json::string(&request.agent_id)),
                ("mention_rule", Json::string("lead")),
                ("parent_id", Json::string(&parent.id)),
                (
                    "origin",
                    Json::object(vec![("handoff_from", Json::string(&parent.id))]),
                ),
            ],
        )?;
        self.join(&id, "agent", &request.agent_id, "lead")?;
        Ok(id)
    }

    /// A line in the parent conversation that says where the work went.
    fn note_handoff(
        &self,
        parent_id: &str,
        agent_id: &str,
        job_id: &str,
    ) -> Result<(), ConversationError> {
        let message_id = self.mint("msg");
        self.append(
            EventType::MessagePosted,
            parent_id,
            vec![
                ("message_id", Json::string(&message_id)),
                (
                    "author",
                    Json::object(vec![("kind", Json::string("hutch")), ("id", Json::Null)]),
                ),
                (
                    "content",
                    text_content(&format!(
                        "Hutch handed this to {agent_id} in a job conversation ({job_id})."
                    )),
                ),
                ("mentions", Json::Array(Vec::new())),
                ("in_reply_to", Json::Null),
                ("run_id", Json::Null),
            ],
        )
        .map(|_| ())
    }
}

fn check_request(request: &HandoffRequest) -> Result<(), ConversationError> {
    if request.item_ids.len() > MAX_HANDOFF_ITEMS {
        return Err(ConversationError::new(
            400,
            "too_many_items",
            format!("a hand-off carries at most {MAX_HANDOFF_ITEMS} items"),
        ));
    }
    if request.task.len() > MAX_TASK_BYTES {
        return Err(ConversationError::new(
            413,
            "task_too_large",
            format!("a hand-off task is at most {MAX_TASK_BYTES} bytes"),
        ));
    }
    Ok(())
}
