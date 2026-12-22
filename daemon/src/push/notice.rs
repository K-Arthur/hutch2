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
    pub run_id: String,
    pub bot_id: String,
    pub action_class: String,
    pub summary: String,
    pub requested_at: String,
    pub expires_at: String,
}

impl ApprovalNotice {
    pub fn new(approval: &Approval, bot_id: &str) -> Self {
        Self {
            approval_id: clean(&approval.id, 128, "approval"),
            run_id: clean(&approval.run_id, 128, "run"),
            bot_id: clean(bot_id, BOT_LIMIT, "unknown"),
            action_class: clean(&approval.action_class, ACTION_LIMIT, "action"),
            summary: clean(&approval.summary, SUMMARY_LIMIT, "(no summary)"),
            requested_at: clean(&approval.requested_at, 64, ""),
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
        // Data-only on purpose: a `notification` block is displayed by the FCM
        // SDK when the app is backgrounded or killed, so the bridge's message
        // handler never runs and cannot attach the Approve/Deny actions. High
        // priority wakes the handler and is required for data messages.
        let message = Json::object(vec![
            ("token", Json::string(device_token)),
            ("data", Json::Object(data)),
            (
                "android",
                Json::object(vec![("priority", Json::string("high"))]),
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
