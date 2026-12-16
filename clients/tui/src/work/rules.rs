use serde::Deserialize;

use crate::work::time::short_date;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct RuleScope {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct RuleSendException {
    #[serde(default)]
    pub thread_id: String,
    #[serde(default)]
    pub user_participated: bool,
    #[serde(default)]
    pub same_recipients: bool,
    #[serde(default)]
    pub attachment_count: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct StandingRule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub action_class: String,
    #[serde(default)]
    pub scope: RuleScope,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub expires_at: String,
    #[serde(default)]
    pub max_uses: u32,
    #[serde(default)]
    pub uses_used: u32,
    #[serde(default)]
    pub send_exception: Option<RuleSendException>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub revoked_at: Option<String>,
}

impl StandingRule {
    pub fn remaining_uses(&self) -> u32 {
        self.max_uses.saturating_sub(self.uses_used)
    }

    pub fn is_active(&self) -> bool {
        self.state == "active"
    }

    pub fn state_word(&self) -> &str {
        match self.state.as_str() {
            "active" => "active",
            "revoked" => "revoked",
            "expired" => "expired",
            "exhausted" => "exhausted",
            "" => "unknown",
            other => other,
        }
    }

    pub fn scope_label(&self) -> String {
        if let Some(exception) = &self.send_exception {
            return format!(
                "Replies in thread {} ({} recipients, no attachments)",
                exception.thread_id,
                if exception.same_recipients {
                    "same"
                } else {
                    "changed"
                }
            );
        }
        match self.scope.kind.as_str() {
            "action_class" => format!("{} actions (any scope)", self.action_class),
            "" => format!("{} · scope not recorded", self.action_class),
            kind => format!("{} · {} {}", self.action_class, kind, self.scope.value),
        }
    }

    pub fn expiry_label(&self) -> String {
        format!("expires {}", short_date(&self.expires_at))
    }

    pub fn uses_label(&self) -> String {
        format!("{} uses left", self.remaining_uses())
    }

    pub fn detail_label(&self) -> String {
        let mut parts = vec![self.uses_label(), self.expiry_label()];
        if let Some(exception) = &self.send_exception {
            parts.insert(
                0,
                format!(
                    "thread {} · no attachments · {} attachments",
                    exception.thread_id, exception.attachment_count
                ),
            );
        }
        if self.state != "active" {
            parts.push(format!("state {}", self.state_word()));
        }
        if let Some(revoked) = &self.revoked_at {
            parts.push(format!("revoked {}", short_date(revoked)));
        }
        parts.join(" · ")
    }

    pub fn edit_body(
        &self,
        scope_kind: &str,
        scope_value: &str,
        expires_at: &str,
        max_uses: u32,
    ) -> serde_json::Value {
        serde_json::json!({
            "scope_kind": scope_kind,
            "scope_value": scope_value,
            "expires_at": expires_at,
            "max_uses": max_uses,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_uses_and_labels_are_from_the_store_fields() {
        let rule = StandingRule {
            id: "rule-1".into(),
            action_class: "write".into(),
            scope: RuleScope {
                kind: "path".into(),
                value: "~/notes".into(),
            },
            state: "active".into(),
            expires_at: "2026-12-22T12:00:00.000Z".into(),
            max_uses: 100,
            uses_used: 59,
            created_at: "2026-12-15T12:00:00.000Z".into(),
            updated_at: "2026-12-15T12:00:00.000Z".into(),
            ..StandingRule::default()
        };
        assert_eq!(rule.remaining_uses(), 41);
        assert_eq!(rule.scope_label(), "write · path ~/notes");
        assert_eq!(rule.uses_label(), "41 uses left");
        assert_eq!(rule.expiry_label(), "expires Dec 22");
        assert_eq!(rule.state_word(), "active");
    }
}
