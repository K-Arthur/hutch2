//! Scheduled and triggered work posts into the agent's routine conversation.
//! The turn starts at once when the agent is free; when it is answering
//! something else the firing waits in the queue, up to `ROUTINE_WAIT`, and
//! runs after it instead of being skipped.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::conversations::{CreateRequest, PostOutcome, PostRequest, RunRecordSpec, TurnExtras};
use crate::json::Json;

use super::records::SCHEDULER_SOURCE;

pub(super) type StartError = (u16, &'static str, String);

/// How long a routine or trigger firing may wait for a busy agent.
pub(super) const ROUTINE_WAIT: u64 = 30 * 60;

pub(super) enum BotStart {
    Started(String),
    Queued {
        conversation_id: String,
        turn_id: String,
    },
}

pub(super) fn routine_conversation(
    state: &Arc<ChannelState>,
    bot_id: &str,
) -> Result<String, String> {
    state
        .conversations
        .keyed(CreateRequest {
            kind: "routine".to_string(),
            agent_id: bot_id.to_string(),
            title: Some(format!("Routines for {bot_id}")),
            key: Some(format!("routine:{bot_id}")),
            peer: None,
            members: Vec::new(),
            mention_rule: None,
        })
        .map_err(|error| error.message)
}

pub(super) fn start_bot_run(
    state: &Arc<ChannelState>,
    bot_id: &str,
    prompt: &str,
    origin_ref: String,
    record_reason: &'static str,
    record_raw: Json,
) -> Result<BotStart, StartError> {
    let refused =
        |error: crate::conversations::ConversationError| (error.status, error.code, error.message);
    let conversation_id = routine_conversation(state, bot_id)
        .map_err(|message| (502, "routine_conversation_failed", message))?;
    let request = PostRequest {
        author_kind: "hutch",
        author_id: Some(origin_ref.clone()),
        text: prompt.to_string(),
        prompt: None,
        in_reply_to: None,
        deadline: crate::time::add_seconds(&crate::time::now_rfc3339(), ROUTINE_WAIT),
        extras: TurnExtras {
            origin_ref: Some(origin_ref),
            run_record: Some(RunRecordSpec {
                source: SCHEDULER_SOURCE,
                reason: record_reason,
                raw: record_raw,
            }),
            ..TurnExtras::default()
        },
    };
    match state
        .conversations
        .post_now(&conversation_id, request)
        .map_err(refused)?
    {
        PostOutcome::Started { run_id, .. } => Ok(BotStart::Started(run_id)),
        PostOutcome::Queued { turn_id, .. } => Ok(BotStart::Queued {
            conversation_id,
            turn_id,
        }),
        PostOutcome::Ended { detail, .. } => Err((409, "turn_refused", detail)),
    }
}

/// A firing already waiting for this agent, so another one for the same
/// routine is skipped rather than piled up behind a long turn.
pub(super) fn waiting_turn(
    state: &Arc<ChannelState>,
    bot_id: &str,
) -> Result<Option<String>, String> {
    let routine = state
        .store
        .conversation_by_key(&format!("routine:{bot_id}"))
        .map_err(|error| error.to_string())?;
    Ok(routine.and_then(|meta| {
        meta.open_turns
            .into_iter()
            .find(|turn| turn.run_id.is_none())
            .map(|turn| turn.turn_id)
    }))
}

/// The record a queued firing leaves, in place of a run id.
pub(super) fn queued_entries(conversation_id: &str, turn_id: &str) -> Vec<(&'static str, Json)> {
    vec![
        ("conversation_id", Json::string(conversation_id)),
        ("turn_id", Json::string(turn_id)),
    ]
}

/// Whether the agent's routine conversation has a turn open, running or
/// waiting, so a routine that skips on overlap leaves it alone.
pub(super) fn agent_busy(state: &Arc<ChannelState>, bot_id: &str) -> Result<bool, String> {
    let routine = state
        .store
        .conversation_by_key(&format!("routine:{bot_id}"))
        .map_err(|error| error.to_string())?;
    Ok(routine.is_some_and(|meta| !meta.open_turns.is_empty()))
}
