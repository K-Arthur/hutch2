//! Shared mail value types, provider capabilities and the stable error shape
//! every `/v1/mail/*` route reports through.

use crate::json::Json;

use super::util::json_strings;

#[derive(Clone, Debug)]
pub struct MailError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl MailError {
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_string(),
            message: message.into(),
            retryable: false,
        }
    }

    pub fn retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, "invalid_request", message)
    }

    pub fn not_found(code: &str, message: impl Into<String>) -> Self {
        Self::new(404, code, message)
    }

    pub fn conflict(code: &str, message: impl Into<String>) -> Self {
        Self::new(409, code, message)
    }

    pub fn provider(code: &str, message: impl Into<String>) -> Self {
        Self::new(502, code, message).retryable(true)
    }

    pub(crate) fn to_problem(&self) -> crate::channel::problem::Problem {
        crate::channel::problem::Problem::new(&self.code, &self.message).retryable(self.retryable)
    }
}

pub type MailResult<T> = Result<T, MailError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Gmail,
    Microsoft365,
    ImapSmtp,
}

impl ProviderKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "gmail" => Some(Self::Gmail),
            "microsoft365" | "outlook" => Some(Self::Microsoft365),
            "imap_smtp" | "imap" | "smtp" => Some(Self::ImapSmtp),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gmail => "gmail",
            Self::Microsoft365 => "microsoft365",
            Self::ImapSmtp => "imap_smtp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Gmail => "Gmail",
            Self::Microsoft365 => "Microsoft 365 / Outlook",
            Self::ImapSmtp => "Custom IMAP and SMTP",
        }
    }

    pub fn auth_kind(self) -> &'static str {
        match self {
            Self::Gmail | Self::Microsoft365 => "oauth",
            Self::ImapSmtp => "password",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Capabilities {
    pub read: bool,
    pub search: bool,
    pub draft: bool,
    pub send: bool,
    pub archive: bool,
    pub label: bool,
    pub folder: bool,
    pub mark_read: bool,
    pub undelete: bool,
}

impl Capabilities {
    pub fn all() -> Self {
        Self {
            read: true,
            search: true,
            draft: true,
            send: true,
            archive: true,
            label: true,
            folder: true,
            mark_read: true,
            undelete: false,
        }
    }

    pub fn none() -> Self {
        Self {
            read: false,
            search: false,
            draft: false,
            send: false,
            archive: false,
            label: false,
            folder: false,
            mark_read: false,
            undelete: false,
        }
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("read", Json::from(self.read)),
            ("search", Json::from(self.search)),
            ("draft", Json::from(self.draft)),
            ("send", Json::from(self.send)),
            ("archive", Json::from(self.archive)),
            ("label", Json::from(self.label)),
            ("folder", Json::from(self.folder)),
            ("mark_read", Json::from(self.mark_read)),
            ("undelete", Json::from(self.undelete)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub role: Option<String>,
}

impl Folder {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("name", Json::string(&self.name)),
            ("role", Json::from(self.role.clone())),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct SendAs {
    pub email: String,
    pub name: Option<String>,
    pub default: bool,
    pub verified: bool,
}

impl SendAs {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("email", Json::string(&self.email)),
            ("name", Json::from(self.name.clone())),
            ("default", Json::from(self.default)),
            ("verified", Json::from(self.verified)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct AttachmentMeta {
    pub id: String,
    pub name: String,
    pub content_type: String,
    pub size_bytes: u64,
}

impl AttachmentMeta {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("name", Json::string(&self.name)),
            ("content_type", Json::string(&self.content_type)),
            ("size_bytes", Json::from(self.size_bytes)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct MessageView {
    pub id: String,
    pub thread_id: String,
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub date: Option<String>,
    pub snippet: String,
    pub body_text: String,
    pub body_truncated: bool,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub attachments: Vec<AttachmentMeta>,
    pub unread: bool,
    pub labels: Vec<String>,
    pub folder: Option<String>,
}

impl MessageView {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("thread_id", Json::string(&self.thread_id)),
            ("from", Json::string(&self.from)),
            ("to", json_strings(&self.to)),
            ("cc", json_strings(&self.cc)),
            ("subject", Json::string(&self.subject)),
            ("date", Json::from(self.date.clone())),
            ("snippet", Json::string(&self.snippet)),
            ("body_text", Json::string(&self.body_text)),
            ("body_truncated", Json::from(self.body_truncated)),
            ("message_id", Json::from(self.message_id.clone())),
            ("in_reply_to", Json::from(self.in_reply_to.clone())),
            ("references", json_strings(&self.references)),
            (
                "attachments",
                Json::Array(
                    self.attachments
                        .iter()
                        .map(AttachmentMeta::to_json)
                        .collect(),
                ),
            ),
            ("unread", Json::from(self.unread)),
            ("labels", json_strings(&self.labels)),
            ("folder", Json::from(self.folder.clone())),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct ThreadSummary {
    pub id: String,
    pub subject: String,
    pub snippet: String,
    pub from: String,
    pub participants: Vec<String>,
    pub message_ids: Vec<String>,
    pub message_count: u32,
    pub unread: bool,
    pub important: bool,
    pub labels: Vec<String>,
    pub folder: Option<String>,
    pub last_message_at: Option<String>,
}

impl ThreadSummary {
    pub fn to_json(&self, account_id: &str) -> Json {
        Json::object(vec![
            ("account_id", Json::string(account_id)),
            ("thread_id", Json::string(&self.id)),
            ("subject", Json::string(&self.subject)),
            ("snippet", Json::string(&self.snippet)),
            ("from", Json::string(&self.from)),
            ("participants", json_strings(&self.participants)),
            ("message_ids", json_strings(&self.message_ids)),
            ("message_count", Json::from(self.message_count)),
            ("unread", Json::from(self.unread)),
            ("important", Json::from(self.important)),
            ("labels", json_strings(&self.labels)),
            ("folder", Json::from(self.folder.clone())),
            ("last_message_at", Json::from(self.last_message_at.clone())),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct ThreadView {
    pub id: String,
    pub subject: String,
    pub participants: Vec<String>,
    pub message_ids: Vec<String>,
    pub labels: Vec<String>,
    pub messages: Vec<MessageView>,
}

impl ThreadView {
    pub fn to_json(&self, account_id: &str) -> Json {
        Json::object(vec![
            ("account_id", Json::string(account_id)),
            ("thread_id", Json::string(&self.id)),
            ("subject", Json::string(&self.subject)),
            ("participants", json_strings(&self.participants)),
            ("message_ids", json_strings(&self.message_ids)),
            ("labels", json_strings(&self.labels)),
            (
                "messages",
                Json::Array(self.messages.iter().map(MessageView::to_json).collect()),
            ),
            ("untrusted", Json::from(true)),
        ])
    }
}

#[derive(Clone, Debug, Default)]
pub struct SearchQuery {
    pub query: String,
    pub folder: Option<String>,
    pub label: Option<String>,
    pub unread: bool,
    pub important: bool,
    pub limit: u32,
    pub page_token: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SearchPage {
    pub threads: Vec<ThreadSummary>,
    pub next_page_token: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OutgoingAttachment {
    pub name: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct OutgoingMessage {
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<OutgoingAttachment>,
    pub message_id: String,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub reply_to_provider_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SendReceipt {
    pub provider_message_id: String,
    pub provider_thread_id: Option<String>,
}

mod actions;
pub use actions::{ActionKind, ActionOutcome, ActionRequest};
