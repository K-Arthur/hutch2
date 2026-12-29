//! C3 1.6.0: agent and conversation records. Every type here is
//! store-scoped (no `run_id`), and every conversation record carries its
//! `conversation_id` and a `conv_seq` that the store assigns, monotonic per
//! conversation.

use crate::json::Json;

use super::shape::{
    require, require_bool, require_enum, require_integer, require_nonempty,
    require_nullable_string, require_object, require_string,
};

pub(super) const EVENT_TYPES: &[&str] = &[
    "agent.created",
    "agent.updated",
    "agent.archived",
    "agent.cloned",
    "conversation.created",
    "conversation.updated",
    "conversation.archived",
    "participant.joined",
    "participant.left",
    "message.posted",
    "turn.queued",
    "turn.started",
    "turn.ended",
    "session.opened",
    "session.reopened",
    "session.lost",
];

pub(super) const KINDS: &[&str] = &["dm", "group", "routine", "channel", "job"];
const MENTION_RULES: &[&str] = &["lead", "mentions_only"];
const AUTHORS: &[&str] = &["user", "agent", "peer", "hutch"];
const PARTICIPANTS: &[&str] = &["agent", "peer"];
const ROLES: &[&str] = &["lead", "member", "peer"];
const TURN_ENDS: &[&str] = &[
    "end_turn",
    "cancelled",
    "error",
    "refused",
    "dropped",
    "expired",
];
const SESSION_METHODS: &[&str] = &["new", "load"];

pub(super) fn is_type(event_type: &str) -> bool {
    EVENT_TYPES.contains(&event_type)
}

/// The scope rule for these records: no run, an optional session.
pub(super) fn validate_scope(event: &Json, event_type: &str) -> Result<(), String> {
    if event.get("run_id").is_some() || event.get("run_seq").is_some() {
        return Err(format!("{event_type}: run_id and run_seq are not used"));
    }
    match event.get("session_id") {
        None | Some(Json::String(_)) | Some(Json::Null) => Ok(()),
        Some(_) => Err(format!("{event_type}: session_id must be a string or null")),
    }
}

pub(super) fn validate(event_type: &str, payload: &Json) -> Result<(), String> {
    if event_type.starts_with("agent.") {
        return validate_agent(event_type, payload);
    }
    require_nonempty(payload, "conversation_id", event_type)?;
    require_integer(payload, "conv_seq", 1, event_type)?;
    match event_type {
        "conversation.created" => validate_created(payload),
        "conversation.updated" => validate_updated(payload),
        "conversation.archived" => require_bool(payload, "archived", event_type).map(|_| ()),
        "participant.joined" | "participant.left" => validate_participant(event_type, payload),
        "message.posted" => validate_message(payload),
        "turn.queued" | "turn.started" | "turn.ended" => validate_turn(event_type, payload),
        _ => validate_session(event_type, payload),
    }
}

fn validate_agent(event_type: &str, payload: &Json) -> Result<(), String> {
    require_nonempty(payload, "agent_id", event_type)?;
    match event_type {
        "agent.archived" => require_bool(payload, "archived", event_type).map(|_| ()),
        "agent.cloned" => require_nonempty(payload, "source_id", event_type),
        "agent.created" => require_object(require(payload, "origin", event_type)?, event_type),
        _ => require_array(payload, "changed", event_type),
    }
}

fn validate_created(payload: &Json) -> Result<(), String> {
    let context = "conversation.created";
    require_enum(payload, "kind", KINDS, context)?;
    require_string(payload, "title", context)?;
    require_nullable_string(payload, "lead_agent_id", context)?;
    require_enum(payload, "mention_rule", MENTION_RULES, context)?;
    require_nullable_string(payload, "parent_id", context)?;
    match payload.get("origin") {
        Some(Json::Null) | None => Ok(()),
        Some(origin) => require_object(origin, "conversation.created origin"),
    }
}

fn validate_updated(payload: &Json) -> Result<(), String> {
    let context = "conversation.updated";
    let mut changed = 0;
    if payload.get("title").is_some() {
        require_string(payload, "title", context)?;
        changed += 1;
    }
    if payload.get("lead_agent_id").is_some() {
        require_nullable_string(payload, "lead_agent_id", context)?;
        changed += 1;
    }
    if payload.get("mention_rule").is_some() {
        require_enum(payload, "mention_rule", MENTION_RULES, context)?;
        changed += 1;
    }
    if changed == 0 {
        return Err(format!("{context}: changes nothing"));
    }
    Ok(())
}

fn validate_participant(context: &str, payload: &Json) -> Result<(), String> {
    let participant = require(payload, "participant", context)?;
    require_object(participant, context)?;
    require_enum(participant, "kind", PARTICIPANTS, context)?;
    require_nonempty(participant, "id", context)?;
    require_enum(payload, "role", ROLES, context)
}

fn validate_message(payload: &Json) -> Result<(), String> {
    let context = "message.posted";
    require_nonempty(payload, "message_id", context)?;
    let author = require(payload, "author", context)?;
    require_object(author, context)?;
    require_enum(author, "kind", AUTHORS, context)?;
    require_nullable_string(author, "id", context)?;
    let content = require(payload, "content", context)?
        .as_array()
        .ok_or_else(|| format!("{context}: content must be an array"))?;
    for block in content {
        require_object(block, context)?;
        require_enum(block, "type", &["text"], context)?;
        require_string(block, "text", context)?;
    }
    require_array(payload, "mentions", context)?;
    require_nullable_string(payload, "in_reply_to", context)?;
    require_nullable_string(payload, "run_id", context)
}

fn validate_turn(context: &str, payload: &Json) -> Result<(), String> {
    require_nonempty(payload, "turn_id", context)?;
    require_nonempty(payload, "agent_id", context)?;
    match context {
        "turn.queued" => {
            require_nonempty(payload, "message_id", context)?;
            require_nullable_string(payload, "deadline", context)?;
            // 1.7.0: a group turn's round and the person's message behind it.
            if payload.get("round").is_some() {
                require_integer(payload, "round", 1, context)?;
            }
            if payload.get("root_message_id").is_some() {
                require_nonempty(payload, "root_message_id", context)?;
            }
            Ok(())
        }
        "turn.started" => require_nonempty(payload, "run_id", context),
        _ => {
            require_nullable_string(payload, "run_id", context)?;
            require_enum(payload, "stop_reason", TURN_ENDS, context)
        }
    }
}

fn validate_session(context: &str, payload: &Json) -> Result<(), String> {
    require_nonempty(payload, "agent_id", context)?;
    require_nullable_string(payload, "acp_session_id", context)?;
    if context == "session.lost" {
        return require_string(payload, "reason", context);
    }
    require_enum(payload, "method", SESSION_METHODS, context)?;
    require_integer(payload, "replayed", 0, context)
}

fn require_array(value: &Json, key: &str, context: &str) -> Result<(), String> {
    let items = require(value, key, context)?
        .as_array()
        .ok_or_else(|| format!("{context}: {key} must be an array"))?;
    if items.iter().any(|item| item.as_str().is_none()) {
        return Err(format!("{context}: {key} items must be strings"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::validate_event;
    use crate::json::{self, Json};

    fn event(event_type: &str, payload: &str) -> Json {
        let text = format!(
            r#"{{"event_id":"evt-1","schema_version":"1.6.0","store_seq":1,"type":"{event_type}","occurred_at":"2026-12-27T00:00:00Z","recorded_at":"2026-12-27T00:00:00Z","source":{{"kind":"hutch","ref":"hutch:conversations","seq":null,"direction":null}},"payload":{payload}}}"#
        );
        json::parse(&text).expect("valid json")
    }

    #[test]
    fn accepts_a_conversation_lifecycle() {
        let records = [
            (
                "conversation.created",
                r#"{"conversation_id":"conv-1","conv_seq":1,"kind":"dm","title":"Chat","lead_agent_id":"default","mention_rule":"lead","parent_id":null,"origin":null}"#,
            ),
            (
                "participant.joined",
                r#"{"conversation_id":"conv-1","conv_seq":2,"participant":{"kind":"agent","id":"default"},"role":"lead"}"#,
            ),
            (
                "message.posted",
                r#"{"conversation_id":"conv-1","conv_seq":3,"message_id":"msg-1","author":{"kind":"user","id":null},"content":[{"type":"text","text":"hi"}],"mentions":[],"in_reply_to":null,"run_id":null}"#,
            ),
            (
                "turn.queued",
                r#"{"conversation_id":"conv-1","conv_seq":4,"turn_id":"turn-1","agent_id":"default","message_id":"msg-1","deadline":null}"#,
            ),
            (
                "turn.ended",
                r#"{"conversation_id":"conv-1","conv_seq":5,"turn_id":"turn-1","agent_id":"default","run_id":"run-1","stop_reason":"end_turn"}"#,
            ),
            (
                "session.reopened",
                r#"{"conversation_id":"conv-1","conv_seq":6,"agent_id":"default","acp_session_id":"s-1","method":"load","replayed":4}"#,
            ),
            (
                "agent.cloned",
                r#"{"agent_id":"mail-two","source_id":"mail"}"#,
            ),
        ];
        for (event_type, payload) in records {
            validate_event(&event(event_type, payload)).expect(event_type);
        }
    }

    #[test]
    fn accepts_the_v16_conformance_records() {
        let records = include_str!("../../../../contracts/conformance/v1.6-records.jsonl");
        for line in records.lines().filter(|line| !line.trim().is_empty()) {
            let record = json::parse(line).expect("record json");
            validate_event(&record).expect("v1.6 record");
        }
    }

    #[test]
    fn accepts_the_v17_group_records_and_refuses_a_zero_round() {
        let records = include_str!("../../../../contracts/conformance/v1.7-records.jsonl");
        for line in records.lines().filter(|line| !line.trim().is_empty()) {
            let record = json::parse(line).expect("record json");
            validate_event(&record).expect("v1.7 record");
        }
        let zero = event(
            "turn.queued",
            r#"{"conversation_id":"conv-1","conv_seq":3,"turn_id":"turn-1","agent_id":"a","message_id":"msg-1","deadline":null,"round":0,"root_message_id":"msg-1"}"#,
        );
        assert!(validate_event(&zero).is_err());
    }

    #[test]
    fn refuses_run_scope_and_bad_payloads() {
        let mut scoped = event(
            "conversation.archived",
            r#"{"conversation_id":"conv-1","conv_seq":2,"archived":true}"#,
        );
        if let Json::Object(entries) = &mut scoped {
            entries.push(("run_id".to_string(), Json::string("run-1")));
        }
        assert!(validate_event(&scoped).is_err());
        let no_seq = event(
            "conversation.archived",
            r#"{"conversation_id":"conv-1","archived":true}"#,
        );
        assert!(validate_event(&no_seq).is_err());
        let empty_update = event(
            "conversation.updated",
            r#"{"conversation_id":"conv-1","conv_seq":2}"#,
        );
        assert!(validate_event(&empty_update).is_err());
        let bad_kind = event(
            "conversation.created",
            r#"{"conversation_id":"conv-1","conv_seq":1,"kind":"private","title":"x","lead_agent_id":null,"mention_rule":"lead","parent_id":null}"#,
        );
        assert!(validate_event(&bad_kind).is_err());
    }
}
