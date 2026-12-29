//! Mailbox action request and outcome types.

use crate::json::Json;

#[derive(Clone, Debug)]
pub enum ActionKind {
    Archive,
    Read,
    Unread,
    Label { name: String, remove: bool },
    Move { folder: String },
}

impl ActionKind {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Read => "read",
            Self::Unread => "unread",
            Self::Label { .. } => "label",
            Self::Move { .. } => "move",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ActionRequest {
    pub kind: ActionKind,
    pub thread_id: Option<String>,
    pub message_ids: Vec<String>,
    pub folder: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ActionOutcome {
    pub affected: Vec<String>,
    pub undo: Json,
}
