//! Mentions in group conversations, who answers a person's message, and the
//! intent a group turn's run is checked against.

use crate::json::Json;
use crate::store::ConversationMeta;

use super::ConversationError;

/// Run origin prefix for group turns: `conversation:<id>:<message id>`.
pub const ORIGIN_PREFIX: &str = "conversation:";

/// An agent in a group and the words that mention it.
#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub id: String,
    pub name: String,
}

pub(crate) fn origin_ref(conversation_id: &str, root_message_id: &str) -> String {
    format!("{ORIGIN_PREFIX}{conversation_id}:{root_message_id}")
}

/// The agents a text mentions, in the order it first mentions them. A
/// mention is `@` and the agent's id or name, not inside a word or an
/// address, compared without regard to ASCII case.
pub(crate) fn mentions(text: &str, members: &[Member]) -> Vec<String> {
    let lowered = text.to_ascii_lowercase();
    let mut found: Vec<(usize, String)> = Vec::new();
    for member in members {
        let first = [&member.id, &member.name]
            .iter()
            .filter(|word| !word.trim().is_empty())
            .filter_map(|word| first_mention(&lowered, &word.to_ascii_lowercase()))
            .min();
        if let Some(position) = first {
            found.push((position, member.id.clone()));
        }
    }
    found.sort();
    found.into_iter().map(|(_, id)| id).collect()
}

fn first_mention(text: &str, word: &str) -> Option<usize> {
    let needle = format!("@{word}");
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(offset) = text[start..].find(&needle) {
        let at = start + offset;
        let end = at + needle.len();
        let before_ok = at == 0 || !is_word(bytes[at - 1]);
        let after_ok = end >= bytes.len() || !is_word(bytes[end]);
        if before_ok && after_ok {
            return Some(at);
        }
        start = at + 1;
    }
    None
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' || byte == b'.'
}

/// Who answers a person's message in a group.
pub(crate) fn targets(meta: &ConversationMeta, mentioned: &[String]) -> Vec<String> {
    if !mentioned.is_empty() {
        return mentioned.to_vec();
    }
    if meta.mention_rule == "lead" {
        return meta.agents().into_iter().take(1).collect();
    }
    Vec::new()
}

pub(crate) fn check_rule(rule: &str) -> Result<(), ConversationError> {
    if rule == "lead" || rule == "mentions_only" {
        return Ok(());
    }
    Err(ConversationError::new(
        400,
        "invalid_mention_rule",
        "mention_rule must be lead or mentions_only",
    ))
}

/// The text of the person's message a group turn's run started from, read
/// for the intent checker. `None` when the origin is not a group turn's.
/// A message an agent or Hutch wrote yields an empty intent, so it can
/// never stand in for the person's.
pub fn stated_intent(store: &crate::store::Store, origin_ref: &str) -> Option<String> {
    let rest = origin_ref.strip_prefix(ORIGIN_PREFIX)?;
    let (conversation_id, message_id) = rest.split_once(':')?;
    let records = store
        .conversation_events(conversation_id, 0, usize::MAX)
        .ok()?;
    let payload = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("message.posted"))
        .filter_map(|record| record.get("payload"))
        .find(|payload| payload.get("message_id").and_then(Json::as_str) == Some(message_id));
    let Some(payload) = payload else {
        return Some(String::new());
    };
    let kind = payload
        .get("author")
        .and_then(|author| author.get("kind"))
        .and_then(Json::as_str);
    if kind != Some("user") {
        return Some(String::new());
    }
    Some(super::view::text_of(payload))
}
