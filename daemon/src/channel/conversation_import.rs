//! `POST /v1/conversations/import`: the one-time import of the desktop's
//! `chats.json` and the TUI's run-derived chats. Importing the same chats
//! again reports them as already imported and changes nothing.

use std::sync::Arc;

use crate::conversations::{ConversationError, ImportChat, ImportReport};
use crate::json::Json;

use super::ChannelState;
use super::conversation_body::{reject_unknown, text};
use super::conversations::Outcome;

pub(super) fn import(state: &Arc<ChannelState>, body: &Json) -> Outcome {
    reject_unknown(body, &["source", "chats"])?;
    let source = text(body, "source")?.unwrap_or_default();
    let chats = body
        .get("chats")
        .and_then(Json::as_array)
        .ok_or_else(|| ConversationError::new(400, "invalid_import", "chats must be an array"))?;
    let chats = chats.iter().map(chat).collect::<Result<Vec<_>, _>>()?;
    let report = state.conversations.import(&source, &chats)?;
    Ok((200, report_json(&report)))
}

/// One chat, in the desktop's field names (`assistant_id`,
/// `linked_run_ids`) or the generic ones (`agent_id`, `run_ids`).
fn chat(value: &Json) -> Result<ImportChat, ConversationError> {
    let field = |names: [&str; 2]| names.iter().find_map(|name| value.get(name));
    let id = text(value, "id")?
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| ConversationError::new(400, "invalid_import", "every chat needs an id"))?;
    let agent_id = field(["agent_id", "assistant_id"])
        .and_then(Json::as_str)
        .unwrap_or(crate::bots::config::MAIN_BOT_ID)
        .to_string();
    let run_ids = field(["run_ids", "linked_run_ids"])
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(ImportChat {
        title: text(value, "title")?.unwrap_or_else(|| "Imported chat".to_string()),
        id,
        agent_id,
        run_ids,
    })
}

fn report_json(report: &ImportReport) -> Json {
    let pairs = |items: &[(String, String)], second: &str| {
        Json::Array(
            items
                .iter()
                .map(|(chat, value)| {
                    Json::object(vec![
                        ("chat_id", Json::string(chat)),
                        (second, Json::string(value)),
                    ])
                })
                .collect(),
        )
    };
    Json::object(vec![
        ("imported", pairs(&report.imported, "conversation_id")),
        (
            "already_imported",
            pairs(&report.already, "conversation_id"),
        ),
        ("skipped", pairs(&report.skipped, "reason")),
    ])
}
