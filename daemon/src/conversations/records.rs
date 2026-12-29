//! The record shapes conversations write, and the checks a message passes
//! before it is stored.

use crate::json::Json;
use crate::store::{ConversationMeta, StoreError};

use super::ops::PostRequest;
use super::{ConversationError, MAX_MESSAGE_BYTES};

pub(crate) fn check_post(
    meta: &ConversationMeta,
    request: &PostRequest,
) -> Result<(), ConversationError> {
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

pub(crate) fn message_entries<'a>(
    message_id: &str,
    request: &PostRequest,
    mentioned: &[String],
) -> Vec<(&'a str, Json)> {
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
        (
            "mentions",
            Json::Array(mentioned.iter().map(Json::string).collect()),
        ),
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
