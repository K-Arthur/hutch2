//! Agents, bots and conversations in the terminal: the roster's lifecycle
//! keys, persistent direct and group conversations, and signed bot packages.
//! All of it goes through the daemon's `/v1/agents`, `/v1/conversations`
//! and `/v1/bot-packages` routes; nothing here keeps a second copy of state
//! the daemon owns beyond what the open screen shows.
use std::path::PathBuf;

use serde_json::Value;

use crate::model::Problem;

pub mod api;
mod app;
pub mod compose;
mod conversation_keys;
pub mod dialog;
mod dialog_keys;
pub mod editor;
mod editor_keys;
mod events;
mod keys;
pub mod model;
pub mod state;
pub mod stream;
pub mod worker;

pub use dialog::{Dialog, Form, FormPurpose, Pick, PickPurpose};
pub use state::{AbcState, Connection, KindFilter, OpenConversation};

use model::{
    AgentRow, Conversation, ConversationPage, HandedOff, Message, Package, Review, Template,
};

#[derive(Debug, Clone)]
pub enum AbcCommand {
    RefreshAgents {
        archived: bool,
    },
    RefreshTemplates,
    CreateAgent {
        body: Value,
        key: String,
    },
    CloneAgent {
        source: String,
        body: Value,
        key: String,
    },
    SetAgentState {
        id: String,
        state: String,
        key: String,
    },
    LoadAgent {
        id: String,
    },
    SaveAgent {
        id: String,
        body: Value,
        key: String,
    },
    RefreshConversations {
        query: String,
    },
    CreateConversation {
        body: Value,
        key: String,
    },
    Open {
        id: String,
    },
    OpenDirect {
        agent_id: String,
        key: String,
    },
    Watch {
        id: String,
        after: u64,
    },
    Unwatch,
    Post {
        id: String,
        text: String,
        key: String,
    },
    Cancel {
        id: String,
        key: String,
    },
    Patch {
        id: String,
        patch: Value,
        key: String,
    },
    AddMember {
        id: String,
        agent_id: String,
        key: String,
    },
    RemoveMember {
        id: String,
        agent_id: String,
        key: String,
    },
    Handoff {
        id: String,
        body: Value,
        key: String,
    },
    Import {
        chats: Vec<Value>,
        key: String,
    },
    RefreshPackages,
    ReviewFile {
        path: PathBuf,
    },
    Install {
        package: Value,
        digest: String,
        key: String,
    },
    AcceptUpdate {
        id: String,
        key: String,
    },
    RemovePackage {
        id: String,
        key: String,
    },
    Export {
        body: Value,
        path: PathBuf,
        key: String,
    },
}

#[derive(Debug, Clone)]
pub enum AbcEvent {
    Agents {
        archived: bool,
        result: Result<Vec<AgentRow>, Problem>,
    },
    Templates(Result<Vec<Template>, Problem>),
    AgentChanged {
        what: &'static str,
        result: Result<AgentRow, Problem>,
    },
    AgentLoaded(Result<AgentRow, Problem>),
    AgentSaved(Result<AgentRow, Problem>),
    Conversations(Result<ConversationPage, Problem>),
    Created(Result<Conversation, Problem>),
    Opened {
        id: String,
        result: Result<(Conversation, Vec<Message>), Problem>,
    },
    Record {
        id: String,
        record: Value,
    },
    RunRecord {
        id: String,
        record: Value,
    },
    Stream {
        id: String,
        lost: Option<String>,
    },
    RunLost {
        id: String,
        run_id: String,
        message: String,
    },
    Posted {
        id: String,
        text: String,
        result: Result<Value, Problem>,
    },
    Cancelled(Result<Value, Problem>),
    Updated {
        what: &'static str,
        result: Result<Conversation, Problem>,
    },
    HandedOff(Result<HandedOff, Problem>),
    Imported(Result<Value, Problem>),
    Packages(Result<Vec<Package>, Problem>),
    Reviewed(Result<(Value, Review), Problem>),
    PackageChanged {
        what: &'static str,
        result: Result<Value, Problem>,
    },
    Exported(Result<(PathBuf, String), Problem>),
}

/// A fresh idempotency key for one user action.
pub fn new_key(kind: &str) -> String {
    format!("{}-{kind}", crate::api::idempotency_key())
}
