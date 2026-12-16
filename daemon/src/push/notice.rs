//! The approval notification shape shared by FCM (and, later, APNs).
//!
//! It carries the bot, the action class and the short human summary the
//! approvals surface already produces, plus the approval id for the phone's
//! decision. It never carries the command, the target value, the prompt or any
//! private-run content.

use crate::json::Json;
use crate::policy::Approval;

pub const CHANNEL_ID: &str = "hutch_approvals";
const SUMMARY_LIMIT: usize = 240;
const BOT_LIMIT: usize = 64;
const ACTION_LIMIT: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalNotice {
    pub approval_id: String,
    pub bot_id: String,
    pub action_class: String,
    pub summary: String,
    pub expires_at: String,
}

impl ApprovalNotice {
    pub fn new(approval: &Approval, bot_id: &str) -> Self {
        Self {
            approval_id: clean(&approval.id, 128, "approval"),
            bot_id: clean(bot_id, BOT_LIMIT, "unknown"),
            action_class: clean(&approval.action_class, ACTION_LIMIT, "action"),
            summary: clean(&approval.summary, SUMMARY_LIMIT, "(no summary)"),
            expires_at: clean(&approval.expires_at, 64, ""),
        }
    }

    pub fn title(&self) -> String {
        format!("Hutch: {} needs approval", self.bot_id)
    }

    pub fn body(&self) -> String {
        format!("{}: {}", self.action_class, self.summary)
    }

    pub fn data(&self) -> Vec<(&'static str, String)> {
        vec![
            ("kind", "hutch_approval".to_string()),
            ("approval_id", self.approval_id.clone()),
            ("bot_id", self.bot_id.clone()),
            ("action_class", self.action_class.clone()),
            ("summary", self.summary.clone()),
            ("expires_at", self.expires_at.clone()),
            ("action_type_id", "hutch-approval".to_string()),
            ("action_approve", "approve_once".to_string()),
            ("action_deny", "deny".to_string()),
        ]
    }

    pub fn fcm_payload(&self, device_token: &str) -> Json {
        let data = self
            .data()
            .into_iter()
            .map(|(key, value)| (key.to_string(), Json::string(value)))
            .collect();
        let message = Json::object(vec![
            ("token", Json::string(device_token)),
            (
                "notification",
                Json::object(vec![
                    ("title", Json::string(self.title())),
                    ("body", Json::string(self.body())),
                ]),
            ),
            ("data", Json::Object(data)),
            (
                "android",
                Json::object(vec![
                    ("priority", Json::string("high")),
                    (
                        "notification",
                        Json::object(vec![
                            ("channel_id", Json::string(CHANNEL_ID)),
                            ("tag", Json::string(&self.approval_id)),
                        ]),
                    ),
                ]),
            ),
        ]);
        Json::object(vec![("message", message)])
    }
}

/// Collapse whitespace and control characters into single spaces, then cap the
/// text by characters (not bytes) so UTF-8 is never split.
pub fn clean(value: &str, limit: usize, fallback: &str) -> String {
    let collapsed = value
        .chars()
        .map(|character| {
            if character.is_control() || character.is_whitespace() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let collapsed = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return fallback.to_string();
    }
    let mut out = String::new();
    for character in collapsed.chars().take(limit) {
        out.push(character);
    }
    if collapsed.chars().count() > limit {
        out.push('…');
    }
    out
}
