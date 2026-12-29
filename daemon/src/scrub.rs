//! Post-execution secret scrub for tool results.
//!
//! Every tool result, error or preview is checked against the saved secret
//! values in Hutch's credential store (through the allowlisted operations)
//! before the model, the transcript or a receipt keeps it. The scrub fails
//! closed: when the saved values cannot be established, content is replaced
//! with a placeholder instead of being passed through. Matching values are
//! never logged or written anywhere new.

use std::fmt;

use crate::json::Json;

mod cache;
mod saved;

pub use saved::SecretScrubber;

pub const REDACTED: &str = "[redacted]";
pub const WITHHELD: &str = "[tool result withheld: secret scrub unavailable]";

const CONTROL_KEYS: &[&str] = &[
    "jsonrpc",
    "id",
    "method",
    "sessionId",
    "sessionUpdate",
    "toolCallId",
    "status",
    "name",
    "kind",
    "type",
    "role",
    "model",
    "event",
    "schema_version",
    "stopReason",
    "decision",
    "reason_code",
];

/// The saved secret values to redact from one scrub check.
#[derive(Clone, Default)]
pub struct SecretScrub {
    values: Vec<String>,
}

impl fmt::Debug for SecretScrub {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SecretScrub")
            .field("count", &self.values.len())
            .finish()
    }
}

impl SecretScrub {
    pub fn new<I: IntoIterator<Item = String>>(values: I) -> Self {
        let mut values: Vec<String> = values
            .into_iter()
            .filter(|value| !value.is_empty())
            .collect();
        values.sort_by_key(|value| std::cmp::Reverse(value.len()));
        values.dedup();
        Self { values }
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Replace every saved secret value in `text` with `REDACTED`.
    pub fn scrub(&self, text: &str) -> String {
        let mut output = text.to_string();
        for value in &self.values {
            if output.contains(value) {
                output = output.replace(value, REDACTED);
            }
        }
        output
    }

    /// Replace every saved secret value in string leaves of `value`.
    pub fn scrub_json(&self, value: &Json) -> Json {
        map_strings(value, &|text| self.scrub(text))
    }
}

/// True for messages whose payload can carry a tool result, permission
/// preview or error rather than plain streaming model text.
pub fn message_needs_scrub(value: &Json) -> bool {
    if value.get("result").is_some() || value.get("error").is_some() {
        return true;
    }
    if value.get("method").and_then(Json::as_str) == Some("session/request_permission") {
        return true;
    }
    value
        .get("params")
        .and_then(|params| params.get("update"))
        .and_then(|update| update.get("sessionUpdate"))
        .and_then(Json::as_str)
        .is_some_and(|kind| kind.starts_with("tool_call"))
}

pub(super) fn map_strings(value: &Json, map: &dyn Fn(&str) -> String) -> Json {
    match value {
        Json::String(text) => Json::String(map(text)),
        Json::Array(items) => {
            Json::Array(items.iter().map(|item| map_strings(item, map)).collect())
        }
        Json::Object(entries) => Json::Object(
            entries
                .iter()
                .map(|(key, item)| (key.clone(), map_strings(item, map)))
                .collect(),
        ),
        other => other.clone(),
    }
}

pub(super) fn withheld_json(value: &Json) -> Json {
    match value {
        Json::String(_) => Json::String(WITHHELD.to_string()),
        Json::Array(items) => Json::Array(items.iter().map(withheld_json).collect()),
        Json::Object(entries) => Json::Object(
            entries
                .iter()
                .map(|(key, item)| {
                    if CONTROL_KEYS.contains(&key.as_str()) {
                        (key.clone(), item.clone())
                    } else {
                        (key.clone(), withheld_json(item))
                    }
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_replaces_saved_values_and_leaves_ordinary_text() {
        let scrub = SecretScrub::new(vec!["saved-secret-123".to_string()]);
        assert_eq!(
            scrub.scrub("before saved-secret-123 after"),
            "before [redacted] after"
        );
        assert_eq!(scrub.scrub("ordinary output"), "ordinary output");
        assert!(SecretScrub::new(Vec::new()).is_empty());
    }

    #[test]
    fn mail_credentials_are_scrubbed_from_tool_output() {
        use crate::provider::CredentialStore;
        const TEST_VAULT_KEY: &str =
            "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";
        let root = std::env::temp_dir().join(format!(
            "hutch-mail-scrub-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        std::fs::create_dir_all(root.join("mail")).expect("mkdir");
        let credentials =
            crate::provider::SystemCredentials::file_store_with_master(&root, TEST_VAULT_KEY)
                .expect("vault");
        credentials
            .mail_credential_store(
                "keychain:hutch/mail/acct-1/oauth",
                r#"{"access_token":"mail-access-secret","refresh_token":"mail-refresh-secret"}"#,
            )
            .expect("store");
        let accounts = Json::object(vec![
            ("version", Json::from(1)),
            (
                "accounts",
                Json::Array(vec![Json::object(vec![(
                    "credential_ref",
                    Json::string("keychain:hutch/mail/acct-1/oauth"),
                )])]),
            ),
        ]);
        std::fs::write(root.join("mail/accounts.json"), accounts.to_string()).expect("write");
        let scrubber = SecretScrubber::new(root.clone(), std::sync::Arc::new(credentials));
        let scrubbed = scrubber.scrub_text("access mail-access-secret refresh mail-refresh-secret");
        assert!(!scrubbed.contains("mail-access-secret"), "{scrubbed}");
        assert!(!scrubbed.contains("mail-refresh-secret"), "{scrubbed}");
        assert!(scrubbed.contains(REDACTED));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn withheld_json_keeps_routing_fields_and_replaces_content() {
        let value = crate::json::parse(
            r#"{"method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","rawOutput":"saved-secret"}}}"#,
        )
        .expect("json");
        let withheld = withheld_json(&value);
        assert_eq!(
            withheld
                .get("params")
                .and_then(|params| params.get("update"))
                .and_then(|update| update.get("sessionUpdate"))
                .and_then(Json::as_str),
            Some("tool_call_update")
        );
        assert!(!withheld.to_string().contains("saved-secret"), "{withheld}");
        assert!(withheld.to_string().contains(WITHHELD));
    }
}
