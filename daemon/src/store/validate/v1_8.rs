//! C3 1.8 store-scoped bot package records: what `bot_packages` installed,
//! offered, updated or removed.

use crate::json::Json;

use super::shape::{require, require_enum, require_nonempty, require_nullable_string};

const BOT_TYPES: &[&str] = &["bot.installed", "bot.updated", "bot.removed"];
const UPDATE_STATES: &[&str] = &["offered", "applied"];

pub(super) fn is_bot_type(event_type: &str) -> bool {
    BOT_TYPES.contains(&event_type)
}

pub(super) fn validate_bot(context: &str, payload: &Json) -> Result<(), String> {
    require_nonempty(payload, "package_id", context)?;
    require_nonempty(payload, "version", context)?;
    let agents = require(payload, "agent_ids", context)?
        .as_array()
        .ok_or_else(|| format!("{context}: agent_ids must be an array"))?;
    if agents.iter().any(|item| item.as_str().is_none()) {
        return Err(format!("{context}: agent_ids items must be strings"));
    }
    match context {
        "bot.installed" => {
            require_nonempty(payload, "publisher_key", context)?;
            require_nonempty(payload, "digest", context)?;
            require_nullable_string(payload, "conversation_id", context)
        }
        "bot.updated" => {
            require_nonempty(payload, "from_version", context)?;
            require_nonempty(payload, "digest", context)?;
            require_enum(payload, "state", UPDATE_STATES, context)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use crate::json;
    use crate::store::validate::validate_event;

    #[test]
    fn accepts_the_v18_package_records_and_refuses_a_bad_state() {
        let records = include_str!("../../../../contracts/conformance/v1.8-records.jsonl");
        let mut last = String::new();
        for line in records.lines().filter(|line| !line.trim().is_empty()) {
            let record = json::parse(line).expect("record json");
            validate_event(&record).expect("v1.8 record");
            last = line.to_string();
        }
        let bad = last.replace("\"type\":\"bot.removed\"", "\"type\":\"bot.updated\"");
        assert!(validate_event(&json::parse(&bad).expect("json")).is_err());
        let scoped = last.replace(
            "\"store_seq\"",
            "\"run_id\":\"run-1\",\"run_seq\":1,\"store_seq\"",
        );
        assert!(validate_event(&json::parse(&scoped).expect("json")).is_err());
    }
}
