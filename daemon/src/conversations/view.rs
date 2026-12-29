//! C1 views of conversations and messages, folded from C3 records.

use crate::json::Json;
use crate::store::ConversationMeta;

pub fn conversation_json(meta: &ConversationMeta) -> Json {
    let participants = meta
        .participants
        .iter()
        .map(|item| {
            // The lead can change after joining, so the role follows it.
            let role = match item.kind.as_str() {
                "agent" if meta.lead_agent_id.as_deref() == Some(item.id.as_str()) => "lead",
                "agent" => "member",
                _ => item.role.as_str(),
            };
            Json::object(vec![
                ("kind", Json::string(&item.kind)),
                ("id", Json::string(&item.id)),
                ("role", Json::string(role)),
            ])
        })
        .collect();
    let turns = meta.open_turns.iter().map(open_turn_json).collect();
    Json::object(vec![
        ("id", Json::string(&meta.id)),
        ("kind", Json::string(&meta.kind)),
        ("title", Json::string(&meta.title)),
        ("lead_agent_id", Json::from(meta.lead_agent_id.clone())),
        ("mention_rule", Json::string(&meta.mention_rule)),
        ("parent_id", Json::from(meta.parent_id.clone())),
        ("archived", Json::from(meta.archived)),
        ("created_at", Json::string(&meta.created_at)),
        ("updated_at", Json::string(&meta.updated_at)),
        ("participants", Json::Array(participants)),
        ("message_count", Json::from(meta.message_count)),
        (
            "last_message",
            meta.last_message
                .as_ref()
                .map(message_payload_json)
                .unwrap_or(Json::Null),
        ),
        ("open_turns", Json::Array(turns)),
        ("conv_seq", Json::from(meta.last_seq)),
    ])
}

fn open_turn_json(turn: &crate::store::OpenTurn) -> Json {
    let state = if turn.run_id.is_some() {
        "running"
    } else {
        "queued"
    };
    Json::object(vec![
        ("turn_id", Json::string(&turn.turn_id)),
        ("agent_id", Json::string(&turn.agent_id)),
        ("message_id", Json::string(&turn.message_id)),
        ("run_id", Json::from(turn.run_id.clone())),
        ("state", Json::string(state)),
    ])
}

/// A `message.posted` record as a C1 message.
pub fn message_json(record: &Json) -> Option<Json> {
    if record.get("type").and_then(Json::as_str) != Some("message.posted") {
        return None;
    }
    let payload = record.get("payload")?;
    let mut message = message_payload_json(payload);
    if let Json::Object(entries) = &mut message {
        entries.push((
            "created_at".to_string(),
            record.get("occurred_at").cloned().unwrap_or(Json::Null),
        ));
    }
    Some(message)
}

/// The text blocks of a `message.posted` payload, joined.
pub(crate) fn text_of(payload: &Json) -> String {
    payload
        .get("content")
        .and_then(Json::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Json::as_str))
                .collect()
        })
        .unwrap_or_default()
}

fn message_payload_json(payload: &Json) -> Json {
    let field = |key: &str| payload.get(key).cloned().unwrap_or(Json::Null);
    let text = text_of(payload);
    Json::object(vec![
        ("id", field("message_id")),
        ("conv_seq", field("conv_seq")),
        ("author", field("author")),
        ("text", Json::string(text)),
        ("content", field("content")),
        ("mentions", field("mentions")),
        ("in_reply_to", field("in_reply_to")),
        ("run_id", field("run_id")),
    ])
}
