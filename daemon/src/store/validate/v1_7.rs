//! C3 1.7 run-scoped delegation records: a sub-task an agent handed to one
//! of its delegates with ZeroClaw's `delegate` tool, inside its own turn.

use crate::json::Json;

use super::shape::{
    require, require_enum, require_integer, require_nonempty, require_nullable_string,
};

pub(super) const DELEGATION_OUTCOMES: &[&str] = &["completed", "failed", "cancelled"];

pub(super) fn validate_delegation(context: &str, payload: &Json) -> Result<(), String> {
    require_nonempty(payload, "approval_id", context)?;
    if context == "delegation.ended" {
        require_nullable_string(payload, "tool_call_id", context)?;
        return require_enum(payload, "outcome", DELEGATION_OUTCOMES, context);
    }
    require_nonempty(payload, "parent_agent_id", context)?;
    let delegates = require(payload, "delegate_agent_ids", context)?
        .as_array()
        .ok_or_else(|| format!("{context}: delegate_agent_ids must be an array"))?;
    if delegates.is_empty() || delegates.iter().any(|item| item.as_str().is_none()) {
        return Err(format!(
            "{context}: delegate_agent_ids must list at least one agent id"
        ));
    }
    require_enum(payload, "mode", &["bounded"], context)?;
    require_integer(payload, "depth", 1, context)?;
    require_nonempty(payload, "decision_id", context)
}

#[cfg(test)]
mod tests {
    use super::super::validate_event;
    use crate::json;

    fn event(event_type: &str, payload: &str) -> crate::json::Json {
        let text = format!(
            r#"{{"event_id":"evt-1","schema_version":"1.7.0","store_seq":3,"run_id":"run-1","run_seq":2,"session_id":"s","type":"{event_type}","occurred_at":"2026-12-28T00:00:00Z","recorded_at":"2026-12-28T00:00:00Z","source":{{"kind":"hutch","ref":"policy","seq":null,"direction":null}},"payload":{payload}}}"#
        );
        json::parse(&text).expect("valid json")
    }

    #[test]
    fn accepts_a_delegation_and_refuses_bad_shapes() {
        let started = event(
            "delegation.started",
            r#"{"approval_id":"ap-1","parent_agent_id":"alpha","delegate_agent_ids":["beta"],"mode":"bounded","depth":1,"decision_id":"d-1"}"#,
        );
        validate_event(&started).expect("started");
        let ended = event(
            "delegation.ended",
            r#"{"approval_id":"ap-1","tool_call_id":"tc-1","outcome":"completed"}"#,
        );
        validate_event(&ended).expect("ended");
        let independent = event(
            "delegation.started",
            r#"{"approval_id":"ap-1","parent_agent_id":"alpha","delegate_agent_ids":["beta"],"mode":"independent","depth":1,"decision_id":"d-1"}"#,
        );
        assert!(validate_event(&independent).is_err());
        let empty = event(
            "delegation.started",
            r#"{"approval_id":"ap-1","parent_agent_id":"alpha","delegate_agent_ids":[],"mode":"bounded","depth":1,"decision_id":"d-1"}"#,
        );
        assert!(validate_event(&empty).is_err());
    }
}
