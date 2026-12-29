//! Group conversation inputs for the C1 routes: the member list on create
//! and adding an agent to a group.

use std::net::TcpStream;
use std::sync::Arc;

use crate::conversations::{ConversationError, MAX_GROUP_AGENTS, conversation_json};
use crate::json::Json;

use super::ChannelState;
use super::conversation_body::{reject_unknown, text};
use super::conversations::{Outcome, answer, idempotent};
use super::http::Request;
use super::problem::Problem;
use super::routes::respond_problem;

/// `POST /v1/conversations/{id}/participants` and
/// `DELETE /v1/conversations/{id}/participants/{agent_id}`.
pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), String> {
    match (request.method.as_str(), parts.len()) {
        ("POST", 4) => idempotent(state, request, stream, "participants", |body| {
            add(state, parts[2], body)
        }),
        ("DELETE", 5) => answer(
            stream,
            200,
            state
                .conversations
                .remove_agent(parts[2], parts[4])
                .map(|meta| conversation_json(&meta)),
        ),
        (_, 4 | 5) => {
            respond_problem(
                stream,
                405,
                Problem::new("method_not_allowed", "method not allowed"),
            );
            Ok(())
        }
        _ => {
            respond_problem(stream, 404, Problem::new("not_found", "route not found"));
            Ok(())
        }
    }
}

/// `member_ids` on a group create: the agents besides the lead.
pub(super) fn member_ids(body: &Json) -> Result<Vec<String>, ConversationError> {
    let invalid = || {
        ConversationError::new(
            400,
            "invalid_roster",
            format!(
                "member_ids is a list of 1 to {} agent ids",
                MAX_GROUP_AGENTS - 1
            ),
        )
    };
    let items = body
        .get("member_ids")
        .and_then(Json::as_array)
        .ok_or_else(invalid)?;
    if items.is_empty() || items.len() >= MAX_GROUP_AGENTS {
        return Err(invalid());
    }
    items
        .iter()
        .map(|item| item.as_str().map(str::to_string).ok_or_else(invalid))
        .collect()
}

pub(super) fn add(state: &Arc<ChannelState>, id: &str, body: &Json) -> Outcome {
    reject_unknown(body, &["agent_id"])?;
    let Some(agent_id) = text(body, "agent_id")? else {
        return Err(ConversationError::new(
            400,
            "agent_required",
            "name the agent to add as agent_id",
        ));
    };
    let meta = state.conversations.add_agent(id, &agent_id)?;
    Ok((200, conversation_json(&meta)))
}
