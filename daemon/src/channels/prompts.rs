//! Store markers for Telegram approval prompts and callback reconciliation.
//!
//! The transcript store is the source of truth across worker restarts: a
//! prompt is sent once per approval, its opaque callback token maps back to
//! the approval and message id, and an update marker records that the inline
//! keyboard has been removed.

use std::collections::HashSet;

use crate::json::Json;
use crate::store::Store;

pub const PROMPT_SENT: &str = "approval prompt sent";
pub const PROMPT_UPDATED: &str = "approval prompt updated";
pub const CALLBACK_REFUSED: &str = "approval callback refused";

#[derive(Clone, Debug)]
pub struct PromptRecord {
    pub run_id: String,
    pub approval_id: String,
    pub token: String,
    pub chat_id: String,
    pub message_id: String,
    pub offered_actions: Vec<String>,
}

pub fn sent_prompts(records: &[Json]) -> Vec<PromptRecord> {
    records.iter().filter_map(sent_prompt).collect::<Vec<_>>()
}

fn sent_prompt(record: &Json) -> Option<PromptRecord> {
    if !is_channel_marker(record, PROMPT_SENT) {
        return None;
    }
    let raw = record.get("raw")?;
    Some(PromptRecord {
        run_id: record.get("run_id").and_then(Json::as_str)?.to_string(),
        approval_id: raw.get("approval_id").and_then(Json::as_str)?.to_string(),
        token: raw
            .get("callback_token")
            .and_then(Json::as_str)?
            .to_string(),
        chat_id: raw.get("chat_id").and_then(Json::as_str)?.to_string(),
        message_id: raw.get("message_id").and_then(Json::as_str)?.to_string(),
        offered_actions: raw
            .get("offered_actions")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    })
}

pub fn updated_markers(records: &[Json]) -> HashSet<(String, String)> {
    records
        .iter()
        .filter(|record| is_channel_marker(record, PROMPT_UPDATED))
        .filter_map(|record| {
            let raw = record.get("raw")?;
            let approval_id = raw.get("approval_id").and_then(Json::as_str)?;
            let message_id = raw.get("message_id").and_then(Json::as_str)?;
            Some((approval_id.to_string(), message_id.to_string()))
        })
        .collect()
}

pub fn find_by_token(records: &[Json], token: &str) -> Option<PromptRecord> {
    sent_prompts(records)
        .into_iter()
        .find(|prompt| prompt.token == token)
}

pub fn record_prompt_sent(store: &Store, prompt: &PromptRecord) -> Result<(), String> {
    let raw = Json::object(vec![
        ("approval_id", Json::string(&prompt.approval_id)),
        ("channel", Json::string("telegram")),
        ("callback_token", Json::string(&prompt.token)),
        ("chat_id", Json::string(&prompt.chat_id)),
        ("message_id", Json::string(&prompt.message_id)),
        (
            "offered_actions",
            Json::Array(prompt.offered_actions.iter().map(Json::string).collect()),
        ),
    ]);
    store
        .append_unmapped(&prompt.run_id, "hutch:channel", PROMPT_SENT, raw)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn record_prompt_updated(
    store: &Store,
    prompt: &PromptRecord,
    outcome: &str,
) -> Result<(), String> {
    let raw = Json::object(vec![
        ("approval_id", Json::string(&prompt.approval_id)),
        ("channel", Json::string("telegram")),
        ("chat_id", Json::string(&prompt.chat_id)),
        ("message_id", Json::string(&prompt.message_id)),
        ("outcome", Json::string(outcome)),
    ]);
    store
        .append_unmapped(&prompt.run_id, "hutch:channel", PROMPT_UPDATED, raw)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn record_callback_refused(
    store: &Store,
    run_id: Option<&str>,
    raw: Json,
) -> Result<(), String> {
    match run_id {
        Some(run_id) => store
            .append_unmapped(run_id, "hutch:channel", CALLBACK_REFUSED, raw)
            .map(|_| ()),
        None => store
            .append_session_unmapped("channel:telegram", "hutch:channel", CALLBACK_REFUSED, raw)
            .map(|_| ()),
    }
    .map_err(|error| error.to_string())
}

fn is_channel_marker(record: &Json, reason: &str) -> bool {
    record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
        && record.get("source").and_then(Json::as_str) == Some("hutch:channel")
        && record.get("reason").and_then(Json::as_str) == Some(reason)
}
