//! Turning a finished run into the agent's reply, and the earlier messages
//! a new engine session is seeded with.

use crate::json::Json;
use crate::store::EventType;

use super::ops::text_content;
use super::queue::ActiveTurn;
use super::{ConversationError, Conversations};

/// Earlier messages sent along when a conversation needs a new session.
const SEED_MESSAGES: usize = 6;

impl Conversations {
    pub(super) fn answer(
        &self,
        active: &ActiveTurn,
        ended: &Json,
    ) -> Result<(), ConversationError> {
        let turn = &active.turn;
        let stop_reason = match ended.get("stop_reason").and_then(Json::as_str) {
            Some("end_turn") => "end_turn",
            Some("cancelled") => "cancelled",
            _ => "error",
        };
        let content = ended.get("content").and_then(Json::as_str).unwrap_or("");
        let mut reply = None;
        // A cancelled or failed turn is not an answer: ZeroClaw may return
        // internal text such as "[turn cancelled via client]" in its content.
        if stop_reason == "end_turn" && !content.trim().is_empty() {
            let meta = self.get(&turn.conversation_id)?;
            let mentioned = if meta.kind == "group" {
                super::mentions::mentions(content, &self.members(&meta))
            } else {
                Vec::new()
            };
            let message_id = self.mint("msg");
            self.append(
                EventType::MessagePosted,
                &turn.conversation_id,
                vec![
                    ("message_id", Json::string(&message_id)),
                    (
                        "author",
                        Json::object(vec![
                            ("kind", Json::string("agent")),
                            ("id", Json::string(&turn.agent_id)),
                        ]),
                    ),
                    ("content", text_content(content)),
                    (
                        "mentions",
                        Json::Array(mentioned.iter().map(Json::string).collect()),
                    ),
                    ("in_reply_to", Json::string(&turn.message_id)),
                    ("run_id", Json::string(&active.run_id)),
                ],
            )?;
            reply = Some((message_id, mentioned));
        }
        self.end_turn(turn, Some(&active.run_id), stop_reason, None)?;
        match reply {
            Some((message_id, mentioned)) => self.follow_up(turn, &message_id, content, &mentioned),
            None => Ok(()),
        }
    }

    /// The last few messages before `message_id`, as plain lines.
    pub(super) fn seed(
        &self,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<Option<String>, ConversationError> {
        let records = self
            .store
            .conversation_events(conversation_id, 0, usize::MAX)
            .map_err(super::ops::store_error)?;
        let lines: Vec<String> = records
            .iter()
            .filter(|record| record.get("type").and_then(Json::as_str) == Some("message.posted"))
            .filter_map(|record| record.get("payload"))
            .take_while(|payload| {
                payload.get("message_id").and_then(Json::as_str) != Some(message_id)
            })
            .filter_map(seed_line)
            .collect();
        if lines.is_empty() {
            return Ok(None);
        }
        let start = lines.len().saturating_sub(SEED_MESSAGES);
        Ok(Some(format!(
            "Earlier in this conversation:\n{}\n\nThe new message follows.\n\n",
            lines[start..].join("\n")
        )))
    }
}

pub(super) fn seed_line(payload: &Json) -> Option<String> {
    let author = payload.get("author")?;
    let who = match author.get("kind").and_then(Json::as_str)? {
        "agent" => format!(
            "Agent {}",
            author.get("id").and_then(Json::as_str).unwrap_or("")
        ),
        "peer" => "Peer".to_string(),
        "hutch" => "Hutch".to_string(),
        _ => "User".to_string(),
    };
    let text: String = payload
        .get("content")?
        .as_array()?
        .iter()
        .filter_map(|block| block.get("text").and_then(Json::as_str))
        .collect();
    Some(format!("{who}: {text}"))
}
