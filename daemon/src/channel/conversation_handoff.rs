//! `POST /v1/conversations/{id}/handoff`: start a job conversation for one
//! agent with the items the person declared from this conversation.

use std::net::TcpStream;
use std::sync::Arc;

use crate::conversations::{ConversationError, HandoffRequest, conversation_json};
use crate::json::Json;

use super::ChannelState;
use super::conversation_body::{reject_unknown, text};
use super::conversations::{Outcome, idempotent};
use super::http::Request;

/// The participant and hand-off routes under a conversation.
pub(super) fn nested(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    match parts.get(3).copied() {
        Some("participants") => Some(super::conversation_groups::route(
            state, request, stream, parts,
        )),
        Some("handoff") if parts.len() == 4 && request.method == "POST" => {
            Some(idempotent(state, request, stream, "handoff", |body| {
                handoff(state, parts[2], body)
            }))
        }
        _ => None,
    }
}

pub(super) fn handoff(state: &Arc<ChannelState>, id: &str, body: &Json) -> Outcome {
    reject_unknown(body, &["agent_id", "task", "item_ids"])?;
    let required = |key: &'static str| -> Result<String, ConversationError> {
        text(body, key)?
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                ConversationError::new(400, "invalid_handoff", format!("{key} is required"))
            })
    };
    let agent_id = required("agent_id")?;
    let task = required("task")?;
    let item_ids = match body.get("item_ids") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str().map(str::to_string).ok_or_else(|| {
                    ConversationError::new(400, "invalid_handoff", "item_ids holds message ids")
                })
            })
            .collect::<Result<_, _>>()?,
        Some(_) => {
            return Err(ConversationError::new(
                400,
                "invalid_handoff",
                "item_ids is a list of message ids",
            ));
        }
    };
    let handed = state.conversations.handoff(
        id,
        HandoffRequest {
            agent_id,
            task,
            item_ids,
        },
    )?;
    let turns = handed
        .posted
        .turns
        .iter()
        .map(|(turn_id, agent_id)| {
            Json::object(vec![
                ("turn_id", Json::string(turn_id)),
                ("agent_id", Json::string(agent_id)),
            ])
        })
        .collect();
    Ok((
        202,
        Json::object(vec![
            ("conversation", conversation_json(&handed.job)),
            ("message_id", Json::string(&handed.posted.message_id)),
            ("turns", Json::Array(turns)),
            ("handoff", handed.handoff.to_json()),
        ]),
    ))
}
